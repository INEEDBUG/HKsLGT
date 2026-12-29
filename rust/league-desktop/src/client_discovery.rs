//! Locate the authenticated local League listener in the current Windows session.

#[path = "ux_launch.rs"]
mod ux_launch;

use crate::lcu::{LcuError, LcuTarget};
use maxgamestudio_league_core::lcu_lockfile::LcuLockfile;
use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Read},
    mem::{offset_of, size_of, size_of_val},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_FILES, ERROR_SUCCESS, FILETIME,
        INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
    },
    Globalization::{CompareStringOrdinal, CSTR_EQUAL},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::AF_INET,
    Storage::FileSystem::{
        GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{
            GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        },
        WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    },
};

const CLIENT_PROCESS: &str = "LeagueClient.exe";
const UI_PROCESS: &str = "LeagueClientUx.exe";
const GAME_PROCESS: &str = "League of Legends.exe";
const LOCKFILE_LIMIT: u64 = 4096;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ClientInstance {
    pub(crate) pid: u32,
    pub(crate) created_at: u64,
}

pub(crate) struct LocalClient {
    process: OwnedHandle,
    pub(crate) instance: ClientInstance,
    install_directory: PathBuf,
    port: u16,
    token: String,
}

impl LocalClient {
    #[cfg(test)]
    pub(crate) fn fixture() -> Option<Self> {
        Self::fixture_at(0)
    }

    #[cfg(test)]
    pub(crate) fn fixture_at(port: u16) -> Option<Self> {
        let executable = std::env::current_exe().ok()?;
        let pid = std::process::id();
        let (process, image, created_at) =
            open_named_process(pid, executable.file_name()?.to_str()?)?;
        Some(Self {
            process,
            instance: ClientInstance { pid, created_at },
            install_directory: image.parent()?.to_owned(),
            port,
            token: "fixture-only".into(),
        })
    }

    pub(crate) fn alive(&self) -> bool {
        // The retained handle refers to the selected process even if Windows recycles its PID.
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }

    pub(crate) fn target(&self) -> Result<LcuTarget<'_>, LcuError> {
        let listeners = ipv4_listeners().map_err(|_| LcuError::InvalidTarget)?;
        if !self.alive() || !owns_loopback_listener(&listeners, self.instance.pid, self.port) {
            return Err(LcuError::InvalidTarget);
        }
        LcuTarget::new(self.port, &self.token)
    }

    pub(crate) fn verified_ux_process(&self) -> io::Result<VerifiedLeagueUx> {
        if !self.alive() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "League 客户端已退出。",
            ));
        }
        let session = session_id(std::process::id()).ok_or_else(|| {
            io::Error::new(io::ErrorKind::PermissionDenied, "无法验证 Windows 会话。")
        })?;
        let ui_pids = league_process_ids()?.ux;
        let install_directory: Vec<_> = self.install_directory.as_os_str().encode_wide().collect();
        let mut matches = Vec::new();
        for pid in ui_pids {
            if session_id(pid) != Some(session) {
                continue;
            }
            let Some((process, image, created_at)) = open_named_process(pid, UI_PROCESS) else {
                continue;
            };
            if created_at < self.instance.created_at {
                continue;
            }
            let Some(parent) = image.parent() else {
                continue;
            };
            let parent: Vec<_> = parent.as_os_str().encode_wide().collect();
            if unsafe {
                CompareStringOrdinal(
                    install_directory.as_ptr(),
                    install_directory.len() as i32,
                    parent.as_ptr(),
                    parent.len() as i32,
                    1,
                )
            } != CSTR_EQUAL
            {
                continue;
            }
            let Some(args) = ux_launch::LaunchDetails::read(&process) else {
                continue;
            };
            if args.owner_pid != self.instance.pid
                || args.port != self.port
                || args.token != self.token
                || unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } != WAIT_TIMEOUT
            {
                continue;
            }
            matches.push(VerifiedLeagueUx {
                process,
                pid,
                created_at,
            });
        }
        if matches.len() != 1 {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                if matches.is_empty() {
                    "未找到与当前客户端对应的 LeagueClientUx 窗口进程。"
                } else {
                    "发现多个与当前客户端对应的 LeagueClientUx 进程。"
                },
            ));
        }
        Ok(matches.pop().expect("one verified League UX process"))
    }

    pub(crate) fn game_executable_candidates(&self) -> io::Result<Vec<PathBuf>> {
        collect_game_executable_candidates(&self.install_directory)
    }
}

pub(crate) struct VerifiedLeagueUx {
    process: OwnedHandle,
    pub(crate) pid: u32,
    pub(crate) created_at: u64,
}

impl VerifiedLeagueUx {
    pub(crate) fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

pub(crate) fn path_eq(left: &Path, right: &Path) -> bool {
    let left: Vec<_> = left.as_os_str().encode_wide().collect();
    let right: Vec<_> = right.as_os_str().encode_wide().collect();
    unsafe {
        CompareStringOrdinal(
            left.as_ptr(),
            left.len() as i32,
            right.as_ptr(),
            right.len() as i32,
            1,
        ) == CSTR_EQUAL
    }
}

fn collect_game_executable_candidates(install_directory: &Path) -> io::Result<Vec<PathBuf>> {
    let mut roots = vec![install_directory.to_owned()];
    if install_directory
        .file_name()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("LeagueClient"))
    {
        if let Some(parent) = install_directory.parent() {
            roots.push(parent.to_owned());
        }
    }
    let mut paths = Vec::new();
    for root in roots {
        let game_dir = root.join("Game");
        let executable = game_dir.join("League of Legends.exe");
        let (Ok(dir_metadata), Ok(exe_metadata)) = (
            fs::symlink_metadata(&game_dir),
            fs::symlink_metadata(&executable),
        ) else {
            continue;
        };
        if !dir_metadata.is_dir()
            || dir_metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || !exe_metadata.is_file()
            || exe_metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            continue;
        }
        if let Ok(path) = fs::canonicalize(executable) {
            if !paths
                .iter()
                .any(|existing: &PathBuf| path_eq(existing, &path))
            {
                paths.push(path);
            }
        }
    }
    Ok(paths)
}

pub(crate) fn discover_clients() -> io::Result<Vec<LocalClient>> {
    let session = session_id(std::process::id()).ok_or_else(io::Error::last_os_error)?;
    let processes = league_process_ids()?;
    if processes.clients.is_empty() {
        return Ok(Vec::new());
    }
    let listeners = ipv4_listeners()?;
    let ui_pids: Vec<_> = processes
        .ux
        .into_iter()
        .filter(|&pid| session_id(pid) == Some(session))
        .collect();
    let mut clients = Vec::new();
    for pid in processes
        .clients
        .into_iter()
        .filter(|&pid| session_id(pid) == Some(session))
    {
        if let Some(client) = read_client(pid, &listeners, &ui_pids) {
            clients.push(client);
        }
    }
    Ok(clients)
}

pub(crate) fn session_id(pid: u32) -> Option<u32> {
    let mut session = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut session) } != 0).then_some(session)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum UpdateProcessState {
    NoClient,
    Client { pid: u32, ux_pid: Option<u32> },
}

pub(crate) fn update_process_state() -> Option<UpdateProcessState> {
    let session = session_id(std::process::id())?;
    league_process_ids().ok()?.for_update(session, session_id)
}

#[derive(Default)]
struct LeagueProcessIds {
    clients: Vec<u32>,
    ux: Vec<u32>,
    games: Vec<u32>,
}

impl LeagueProcessIds {
    fn for_update(
        self,
        session: u32,
        get_session: impl Fn(u32) -> Option<u32>,
    ) -> Option<UpdateProcessState> {
        let in_session = |pids: Vec<u32>| -> Option<Vec<u32>> {
            let mut local = Vec::new();
            for pid in pids {
                if get_session(pid)? == session {
                    local.push(pid);
                }
            }
            Some(local)
        };
        let clients = in_session(self.clients)?;
        let ux = in_session(self.ux)?;
        let games = in_session(self.games)?;
        match (clients.as_slice(), ux.as_slice(), games.as_slice()) {
            ([], [], []) => Some(UpdateProcessState::NoClient),
            ([pid], [] | [_], []) => Some(UpdateProcessState::Client {
                pid: *pid,
                ux_pid: ux.first().copied(),
            }),
            _ => None,
        }
    }
}

fn league_process_ids() -> io::Result<LeagueProcessIds> {
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut process = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut available = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut process) } != 0;
    let mut pids = LeagueProcessIds::default();
    while available {
        let end = process
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(process.szExeFile.len());
        let executable = &process.szExeFile[..end];
        if process_name_matches(executable, CLIENT_PROCESS) {
            pids.clients.push(process.th32ProcessID);
        } else if process_name_matches(executable, UI_PROCESS) {
            pids.ux.push(process.th32ProcessID);
        } else if process_name_matches(executable, GAME_PROCESS) {
            pids.games.push(process.th32ProcessID);
        }
        available = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut process) } != 0;
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
        return Err(error);
    }
    Ok(pids)
}

#[cfg(test)]
mod game_executable_tests {
    use super::collect_game_executable_candidates;
    use std::{fs, path::Path};

    fn create_game_layout(root: &Path) {
        fs::create_dir_all(root.join("Game")).unwrap();
        fs::write(
            root.join("Game/League of Legends.exe"),
            b"synthetic executable",
        )
        .unwrap();
    }

    #[test]
    fn resolves_only_the_selected_client_game_layouts() {
        let base = tempfile::tempdir().unwrap();
        let direct = base.path().join("direct-install");
        let nested_client = base.path().join("nested-install/LeagueClient");
        create_game_layout(&direct);
        create_game_layout(nested_client.parent().unwrap());

        let direct_candidates = collect_game_executable_candidates(&direct).unwrap();
        assert_eq!(
            direct_candidates,
            vec![fs::canonicalize(direct.join("Game/League of Legends.exe")).unwrap()]
        );

        let nested_candidates = collect_game_executable_candidates(&nested_client).unwrap();
        assert_eq!(
            nested_candidates,
            vec![fs::canonicalize(
                nested_client
                    .parent()
                    .unwrap()
                    .join("Game/League of Legends.exe")
            )
            .unwrap()]
        );
    }

    #[test]
    fn missing_game_executable_produces_no_candidate() {
        let base = tempfile::tempdir().unwrap();
        assert!(collect_game_executable_candidates(base.path())
            .unwrap()
            .is_empty());
    }
}

fn process_name_matches(name: &[u16], expected: &str) -> bool {
    name.len() == expected.len()
        && name.iter().zip(expected.bytes()).all(|(&unit, byte)| {
            u8::try_from(unit).is_ok_and(|actual| actual.eq_ignore_ascii_case(&byte))
        })
}
fn process_image(process: &OwnedHandle) -> Option<PathBuf> {
    let mut name = vec![0u16; 32_768];
    let mut units = name.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, name.as_mut_ptr(), &mut units)
    } == 0
    {
        return None;
    }
    Some(OsString::from_wide(&name[..units as usize]).into())
}

fn creation_time(process: &OwnedHandle) -> Option<u64> {
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let ok = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    (ok != 0)
        .then_some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

fn is_local_install_directory(directory: &Path) -> bool {
    let mut components = directory.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    if components.next() != Some(Component::RootDir) {
        return false;
    }
    let volume = [u16::from(letter), b':' as u16, b'\\' as u16, 0];
    if !matches!(
        unsafe { GetDriveTypeW(volume.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE
    ) {
        return false;
    }
    let mut checked = PathBuf::from(prefix.as_os_str());
    checked.push(r"\");
    for part in components {
        let Component::Normal(name) = part else {
            return false;
        };
        checked.push(name);
        if !fs::symlink_metadata(&checked).is_ok_and(|metadata| {
            metadata.is_dir() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
        }) {
            return false;
        }
    }
    true
}

fn open_named_process(pid: u32, expected: &str) -> Option<(OwnedHandle, PathBuf, u64)> {
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return None;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(handle) };
    let image = process_image(&process)?;
    if !image.file_name()?.to_str()?.eq_ignore_ascii_case(expected) {
        return None;
    }

    let created_at = creation_time(&process)?;
    Some((process, image, created_at))
}

fn read_client(
    pid: u32,
    listeners: &[MIB_TCPROW_OWNER_PID],
    ui_pids: &[u32],
) -> Option<LocalClient> {
    let (process, image, created_at) = open_named_process(pid, CLIENT_PROCESS)?;
    let install_directory = image.parent()?;
    if !is_local_install_directory(install_directory) {
        return None;
    }
    let instance = ClientInstance { pid, created_at };
    let (port, token) = read_lockfile(install_directory, instance, listeners)
        .or_else(|| read_ui_connection(install_directory, instance, listeners, ui_pids))?;

    let result = LocalClient {
        process,
        instance,
        install_directory: install_directory.to_owned(),
        port,
        token,
    };
    result.alive().then_some(result)
}

fn read_lockfile(
    directory: &Path,
    instance: ClientInstance,
    listeners: &[MIB_TCPROW_OWNER_PID],
) -> Option<(u16, String)> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(directory.join("lockfile"))
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || metadata.last_write_time() < instance.created_at
    {
        return None;
    }
    let mut contents = String::new();
    if file
        .take(LOCKFILE_LIMIT + 1)
        .read_to_string(&mut contents)
        .ok()? as u64
        > LOCKFILE_LIMIT
    {
        return None;
    }
    let lockfile = LcuLockfile::parse(&contents)?;
    if lockfile.pid != instance.pid
        || !owns_loopback_listener(listeners, instance.pid, lockfile.port)
    {
        return None;
    }
    Some((lockfile.port, lockfile.token.to_owned()))
}

fn read_ui_connection(
    directory: &Path,
    instance: ClientInstance,
    listeners: &[MIB_TCPROW_OWNER_PID],
    ui_pids: &[u32],
) -> Option<(u16, String)> {
    let directory: Vec<_> = directory.as_os_str().encode_wide().collect();
    let mut verified = ui_pids.iter().filter_map(|&pid| {
        let (ui, image, creation) = open_named_process(pid, UI_PROCESS)?;
        if creation < instance.created_at {
            return None;
        }
        let parent: Vec<_> = image.parent()?.as_os_str().encode_wide().collect();
        let matches = unsafe {
            CompareStringOrdinal(
                directory.as_ptr(),
                directory.len() as i32,
                parent.as_ptr(),
                parent.len() as i32,
                1,
            )
        } == CSTR_EQUAL;
        if !matches {
            return None;
        }
        let args = ux_launch::LaunchDetails::read(&ui)?;
        if args.owner_pid != instance.pid
            || !owns_loopback_listener(listeners, instance.pid, args.port)
            || unsafe { WaitForSingleObject(ui.as_raw_handle(), 0) } != WAIT_TIMEOUT
        {
            return None;
        }
        Some(args)
    });
    let connection = verified.next()?;
    if verified.any(|args| args != connection) {
        return None;
    }
    Some((connection.port, connection.token))
}

fn owns_loopback_listener(listeners: &[MIB_TCPROW_OWNER_PID], pid: u32, port: u16) -> bool {
    let localhost = u32::from_ne_bytes([127, 0, 0, 1]);
    let mut matching = listeners.iter().filter(|entry| {
        u16::from_be(entry.dwLocalPort as u16) == port
            && (entry.dwLocalAddr == 0 || entry.dwLocalAddr == localhost)
    });
    matching
        .next()
        .is_some_and(|entry| entry.dwOwningPid == pid)
        && matching.all(|entry| entry.dwOwningPid == pid)
}

fn ipv4_listeners() -> io::Result<Vec<MIB_TCPROW_OWNER_PID>> {
    // Read tables that fit in one call, with DWORD alignment for the header and rows.
    const WORDS: usize = (offset_of!(MIB_TCPTABLE_OWNER_PID, table)
        + 128 * size_of::<MIB_TCPROW_OWNER_PID>())
    .div_ceil(size_of::<u32>());
    read_ipv4_listeners(&mut [0u32; WORDS])
}

fn read_ipv4_listeners(initial: &mut [u32]) -> io::Result<Vec<MIB_TCPROW_OWNER_PID>> {
    let mut expanded = Vec::new();
    for attempt in 0..=3 {
        let data = if attempt == 0 {
            &mut *initial
        } else {
            expanded.as_mut_slice()
        };
        let mut length =
            u32::try_from(size_of_val(data)).map_err(|_| io::ErrorKind::InvalidData)?;
        let status = unsafe {
            GetExtendedTcpTable(
                data.as_mut_ptr().cast(),
                &mut length,
                0,
                AF_INET.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            if attempt == 3 {
                break;
            }
            expanded.resize((length as usize).div_ceil(size_of::<u32>()), 0);
            continue;
        }
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }

        let offset = offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        let count = data.first().copied().unwrap_or_default() as usize;
        let capacity = size_of_val(data).saturating_sub(offset) / size_of::<MIB_TCPROW_OWNER_PID>();
        if count > capacity {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if count == 0 {
            return Ok(Vec::new());
        }
        let rows = unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast::<u8>().add(offset).cast(), count)
        };
        return Ok(rows.to_vec());
    }
    Err(io::Error::from_raw_os_error(
        ERROR_INSUFFICIENT_BUFFER as i32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};

    #[test]
    fn update_processes_require_a_known_idle_candidate_in_this_session() {
        let classify = |clients: &[u32], ux: &[u32], games: &[u32]| {
            LeagueProcessIds {
                clients: clients.to_vec(),
                ux: ux.to_vec(),
                games: games.to_vec(),
            }
            .for_update(1, |pid| match pid {
                9 => Some(2),
                10 => None,
                _ => Some(1),
            })
        };

        assert_eq!(
            classify(&[9], &[9], &[9]),
            Some(UpdateProcessState::NoClient)
        );
        assert_eq!(
            classify(&[2], &[3], &[]),
            Some(UpdateProcessState::Client {
                pid: 2,
                ux_pid: Some(3),
            })
        );
        assert_eq!(
            classify(&[2], &[], &[]),
            Some(UpdateProcessState::Client {
                pid: 2,
                ux_pid: None,
            })
        );
        assert_eq!(classify(&[2], &[3], &[4]), None);
        assert_eq!(classify(&[], &[], &[4]), None);
        assert_eq!(classify(&[], &[3], &[]), None);
        assert_eq!(classify(&[2, 3], &[], &[]), None);
        assert_eq!(classify(&[2], &[3, 4], &[]), None);
        assert_eq!(classify(&[2], &[3], &[10]), None);
        assert_eq!(classify(&[10], &[], &[]), None);
    }

    #[test]
    fn rejects_a_second_owner_on_the_same_loopback_port() {
        let wildcard = MIB_TCPROW_OWNER_PID {
            dwLocalPort: u32::from(58031u16.to_be()),
            dwOwningPid: 5432,
            ..Default::default()
        };
        let other = MIB_TCPROW_OWNER_PID {
            dwLocalAddr: u32::from_ne_bytes([127, 0, 0, 1]),
            dwOwningPid: 5433,
            ..wildcard
        };
        assert!(!owns_loopback_listener(&[wildcard, other], 5432, 58031));
    }

    #[test]
    fn binds_the_actual_ipv4_loopback_listener_to_its_owner() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        // An active listener cannot fit in a buffer that only holds the table header.
        for listeners in [
            ipv4_listeners().unwrap(),
            read_ipv4_listeners(&mut [0]).unwrap(),
        ] {
            assert!(owns_loopback_listener(&listeners, std::process::id(), port));
            assert!(!owns_loopback_listener(&listeners, 0, port));
        }
        let process =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, std::process::id()) };
        assert!(!process.is_null());
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        assert!(is_local_install_directory(
            process_image(&process).unwrap().parent().unwrap()
        ));
        assert!(creation_time(&process).unwrap() > 0);
    }
}
