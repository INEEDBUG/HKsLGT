use crate::client_runtime::ClientRuntime;
use base64::{engine::general_purpose::STANDARD, Engine};
use maxgamestudio_league_core::update::{
    compare_league_versions, league_feed_identity, league_update_from_feed, LeagueFeedIdentity,
    LeagueUpdate, UpdateError,
};
use minisign_verify::{PublicKey, Signature};
use reqwest::{
    header::{ACCEPT, ACCEPT_ENCODING, CACHE_CONTROL},
    redirect::Policy,
    Client, ClientBuilder, RequestBuilder, Response, StatusCode, Url,
};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    future::Future,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::{Mutex, OnceCell};

pub(super) const NAMESPACE: &str = "league-update-main";
const LEAGUE_PUBLIC_KEY: &str = include_str!("../league-updater.pub");
const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 16 * 1024;
const INSTALLER_LIMIT: u64 = 64 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum CheckError {
    Configuration,
    Transport,
    TimedOut,
    Status(u16),
    HeadersTooLarge,
    BodyTooLarge,
    InstallerTooLarge,
    Manifest(UpdateError),
    Signature,
    Checksum,
    Storage,
    DestinationExists,
    InstallerMissing,
    NotInstalled,
    InstallerStart,
    Busy,
    NoVerifiedUpdate,
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Configuration => f.write_str("无法初始化 League 更新检查。"),
            Self::Transport => f.write_str("无法连接 League 更新源。"),
            Self::TimedOut => f.write_str("League 更新检查超时。"),
            Self::Status(status) => write!(f, "League 更新源返回 HTTP {status}。"),
            Self::HeadersTooLarge | Self::BodyTooLarge => f.write_str("League 更新清单响应过大。"),
            Self::InstallerTooLarge => f.write_str("League 安装包超过下载大小限制。"),
            Self::Manifest(error) => write!(f, "League 更新清单验证失败。{error}"),
            Self::Signature => f.write_str("League 安装包签名缺失或验证失败。"),
            Self::Checksum => f.write_str("League 安装包校验和不匹配。"),
            Self::Storage => f.write_str("无法保存 League 安装包到下载目录。"),
            Self::DestinationExists => f.write_str("下载目录已有同名文件，请移开原文件后重试。"),
            Self::InstallerMissing => f.write_str("更新安装包未准备好，请重新下载。"),
            Self::NotInstalled => {
                f.write_str("无法确认当前工具箱的安装目录，请选择「仅下载」后手动安装。")
            }
            Self::InstallerStart => {
                f.write_str("安装程序未就绪，工具箱将保持打开。可重试或从下载目录手动安装。")
            }
            Self::Busy => f.write_str("League 更新检查正在进行。"),
            Self::NoVerifiedUpdate => f.write_str("请重新检查 League 更新后下载。"),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UpdateCheck<'a> {
    current_version: &'a str,
    feed: LeagueFeedIdentity,
    available_version: Option<String>,
}

#[derive(Default)]
pub(super) struct LeagueUpdater {
    client: OnceCell<Client>,
    verified: Mutex<Option<DownloadOffer>>,
}

struct DownloadOffer {
    update: LeagueUpdate,
    filename: String,
    public_key: PublicKey,
    signature: Signature,
    sha256: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum InstallOutcome {
    Started,
    Deferred,
    Interrupted,
}

impl LeagueUpdater {
    pub(super) async fn check<'a>(&self, current: &'a str) -> Result<UpdateCheck<'a>, CheckError> {
        // One request owns the candidate until its response is validated. A failed refresh
        // clears the old candidate so a stale button can never select it.
        let mut verified = self.verified.try_lock().map_err(|_| CheckError::Busy)?;
        *verified = None;
        let feed = league_feed_identity(current).map_err(CheckError::Manifest)?;
        let client = self
            .client
            .get_or_try_init(|| async { build_client() })
            .await?;
        let offer = if feed == LeagueFeedIdentity::BETA {
            let (stable, beta) = futures_util::future::join(
                fetch_offer(client, current, LeagueFeedIdentity::STABLE),
                fetch_offer(client, current, feed),
            )
            .await;
            select_beta_update(stable, beta)?
        } else {
            fetch_offer(client, current, feed).await?
        };
        let available_version = offer.as_ref().map(|offer| offer.update.version.clone());
        *verified = offer;
        Ok(UpdateCheck {
            current_version: current,
            feed,
            available_version,
        })
    }

    pub(super) async fn download(
        &self,
        version: &str,
        directory: &Path,
    ) -> Result<PathBuf, CheckError> {
        // Keep this offer locked for the download. A refresh or another click cannot select a
        // different package until the current action finishes.
        let verified = self.verified.try_lock().map_err(|_| CheckError::Busy)?;
        let offer = matching_offer(&verified, version)?;
        let destination = directory.join(&offer.filename);
        match destination.symlink_metadata() {
            Ok(_) => return Err(CheckError::DestinationExists),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(CheckError::Storage),
        }
        download_offer(offer, &destination).await?;
        Ok(destination)
    }

    pub(super) async fn install(
        &self,
        version: &str,
        directory: &Path,
        cleanup: bool,
    ) -> Result<(), CheckError> {
        self.install_verified(version, directory, cleanup, None)
            .await
            .map(|_| ())
    }

    pub(super) async fn prepare(&self, version: &str, directory: &Path) -> Result<(), CheckError> {
        let verified = self.verified.try_lock().map_err(|_| CheckError::Busy)?;
        let offer = matching_offer(&verified, version)?;
        pin_update_installer(offer, directory, true)
            .await
            .map(|_| ())
    }

    pub(super) async fn install_automatic(
        &self,
        version: &str,
        directory: &Path,
        cleanup: bool,
        client: &ClientRuntime,
    ) -> Result<InstallOutcome, CheckError> {
        self.install_verified(version, directory, cleanup, Some(client))
            .await
    }

    async fn install_verified(
        &self,
        version: &str,
        directory: &Path,
        cleanup: bool,
        client: Option<&ClientRuntime>,
    ) -> Result<InstallOutcome, CheckError> {
        let mut verified = self.verified.try_lock().map_err(|_| CheckError::Busy)?;
        let offer = matching_offer(&verified, version)?;
        let scope = install_scope()?;
        let (destination, file) = pin_update_installer(offer, directory, client.is_none()).await?;
        let outcome = handoff_when_idle(
            || async move {
                match client {
                    Some(client) => client.automatic_update_idle().await,
                    None => true,
                }
            },
            async move {
                tauri::async_runtime::spawn_blocking(move || {
                    let _keep_locked = file;
                    start_update(&destination, scope, cleanup)
                })
                .await
                .map_err(|_| CheckError::InstallerStart)?
            },
        )
        .await?;
        if outcome == InstallOutcome::Started {
            *verified = None;
        }
        Ok(outcome)
    }
}

async fn handoff_when_idle<Idle: Future<Output = bool>>(
    mut is_idle: impl FnMut() -> Idle,
    start: impl Future<Output = Result<(), CheckError>>,
) -> Result<InstallOutcome, CheckError> {
    if !is_idle().await {
        return Ok(InstallOutcome::Deferred);
    }
    start.await?;
    // A Windows confirmation can stay open while a new queue starts. An
    // acknowledged installer is already waiting for exit, so do not retry it.
    Ok(if is_idle().await {
        InstallOutcome::Started
    } else {
        InstallOutcome::Interrupted
    })
}

fn matching_offer<'a>(
    verified: &'a Option<DownloadOffer>,
    version: &str,
) -> Result<&'a DownloadOffer, CheckError> {
    verified
        .as_ref()
        .filter(|offer| offer.update.version == version)
        .ok_or(CheckError::NoVerifiedUpdate)
}

async fn pin_update_installer(
    offer: &DownloadOffer,
    directory: &Path,
    download_if_missing: bool,
) -> Result<(PathBuf, std::fs::File), CheckError> {
    let destination = directory.join(&offer.filename);
    // A prior download can be reused only after verifying its actual bytes again.
    match destination.symlink_metadata() {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if !download_if_missing {
                return Err(CheckError::InstallerMissing);
            }
            download_offer(offer, &destination).await?;
        }
        Err(_) => return Err(CheckError::Storage),
    }
    let file = lock_installer(&destination, offer)?;
    Ok((destination, file))
}

async fn download_offer(offer: &DownloadOffer, destination: &Path) -> Result<(), CheckError> {
    let client = client_builder()
        .redirect(Policy::custom(|attempt| {
            if release_redirect_allowed(attempt.previous(), attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .timeout(DOWNLOAD_TIMEOUT)
        .build()
        .map_err(|_| CheckError::Configuration)?;
    let response = release_request(&client, &offer.update.url)
        .send()
        .await
        .map_err(request_error)?;
    save_download(response, offer, destination).await
}

fn install_scope() -> Result<&'static str, CheckError> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    const KEY: &str = r"Software\b1d9ab62-895c-574e-a779-36d3f2ee3611";
    let location =
        |hive| crate::client_launchers::read_registry_string(hive, KEY, "InstallLocation");
    let exe = std::env::current_exe().map_err(|_| CheckError::NotInstalled)?;
    registered_scope(
        &exe,
        location(HKEY_CURRENT_USER),
        location(HKEY_LOCAL_MACHINE),
    )
}

fn registered_scope(
    exe: &Path,
    user: Option<String>,
    machine: Option<String>,
) -> Result<&'static str, CheckError> {
    let matches = |root: &str| {
        let target = Path::new(root.trim_matches('"')).join("MaxGameStudioLeagueToolbox.exe");
        exe.as_os_str().eq_ignore_ascii_case(target.as_os_str())
    };
    match (user.as_deref(), machine.as_deref()) {
        (Some(root), _) if matches(root) => Ok("/currentuser"),
        // The all-users installer can retire a separate per-user installation.
        // Never make that migration on behalf of a one-click update.
        (None, Some(root)) if matches(root) => Ok("/allusers"),
        _ => Err(CheckError::NotInstalled),
    }
}

fn lock_installer(path: &Path, offer: &DownloadOffer) -> Result<std::fs::File, CheckError> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

    // Deny writes and renames through shell launch and the installer's acknowledgement.
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| CheckError::Storage)?;
    let metadata = file.metadata().map_err(|_| CheckError::Storage)?;
    if !metadata.is_file()
        || metadata.len() > INSTALLER_LIMIT
        || path.file_name() != Some(offer.filename.as_ref())
    {
        return Err(CheckError::DestinationExists);
    }
    verify_installer(offer, &mut file)?;
    Ok(file)
}

fn start_update(path: &Path, scope: &str, cleanup: bool) -> Result<(), CheckError> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, WaitForSingleObject},
    };

    let pid = std::process::id();
    let name: Vec<_> = format!("Local\\HKsLGT.Update.{pid}\0")
        .encode_utf16()
        .collect();
    // Only a live request in this session can start an automatic upgrade. A denied
    // UAC prompt, failed preflight or arbitrary double-click must not close the app.
    let ready = unsafe {
        let raw = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
        if raw.is_null() {
            return Err(CheckError::InstallerStart);
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let event = OwnedHandle::from_raw_handle(raw);
        if exists {
            return Err(CheckError::Busy);
        }
        event
    };
    let choice = if cleanup { "delete" } else { "keep" };
    let args = format!("--updated {scope} /HKsLGTUpdate={pid} /HKsLGTPackage={choice}");
    crate::client_launchers::open_executable(path, Some(&args))
        .map_err(|_| CheckError::InstallerStart)?;
    if unsafe { WaitForSingleObject(ready.as_raw_handle(), 60_000) } != WAIT_OBJECT_0 {
        return Err(CheckError::InstallerStart);
    }
    Ok(())
}

fn client_builder() -> ClientBuilder {
    // The pinned reqwest feature uses the platform certificate verifier and expects an
    // installed Rustls crypto provider. The separate LCU client supplies its own trust roots.
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder()
        .tls_backend_rustls()
        .https_only(true)
        .http1_only()
        .no_proxy()
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .connect_timeout(CONNECT_TIMEOUT)
}

fn build_client() -> Result<Client, CheckError> {
    client_builder()
        .redirect(Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| CheckError::Configuration)
}

fn release_redirect_allowed(previous: &[Url], next: &Url) -> bool {
    previous.len() == 1
        && previous[0].host_str() == Some("github.com")
        && next.scheme() == "https"
        && next.host_str() == Some("release-assets.githubusercontent.com")
        && next.port().is_none()
        && next.username().is_empty()
        && next.password().is_none()
}

fn release_request(client: &Client, url: &str) -> RequestBuilder {
    client
        .get(url)
        .header(ACCEPT, "application/octet-stream")
        .header(ACCEPT_ENCODING, "identity")
}

async fn save_download(
    mut response: Response,
    offer: &DownloadOffer,
    destination: &Path,
) -> Result<(), CheckError> {
    if response.status() != StatusCode::OK {
        return Err(CheckError::Status(response.status().as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|size| size > INSTALLER_LIMIT)
    {
        return Err(CheckError::InstallerTooLarge);
    }

    let directory = destination.parent().ok_or(CheckError::Storage)?;
    let mut file = tempfile::Builder::new()
        .prefix(".league-update-")
        .suffix(".part")
        .tempfile_in(directory)
        .map_err(|_| CheckError::Storage)?;
    let mut received = 0;
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        received += chunk.len() as u64;
        if received > INSTALLER_LIMIT {
            return Err(CheckError::InstallerTooLarge);
        }
        file.write_all(&chunk).map_err(|_| CheckError::Storage)?;
    }
    file.rewind().map_err(|_| CheckError::Storage)?;
    verify_installer(offer, file.as_file_mut())?;
    file.as_file().sync_all().map_err(|_| CheckError::Storage)?;

    #[cfg(windows)]
    {
        // Preserve Internet origin metadata normally set by a browser download. Moving the
        // verified file within the same directory also retains its alternate data stream.
        let mut zone = file.path().as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        std::fs::write(zone, "[ZoneTransfer]\r\nZoneId=3\r\n").map_err(|_| CheckError::Storage)?;
    }

    file.persist_noclobber(destination).map_err(|error| {
        if error.error.kind() == io::ErrorKind::AlreadyExists {
            CheckError::DestinationExists
        } else {
            CheckError::Storage
        }
    })?;
    Ok(())
}

fn verify_installer(offer: &DownloadOffer, mut file: impl Read) -> Result<(), CheckError> {
    let mut verifier = offer
        .public_key
        .verify_stream(&offer.signature)
        .map_err(|_| CheckError::Signature)?;
    let mut sha256 = Sha256::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|_| CheckError::Storage)?;
        if count == 0 {
            break;
        }
        verifier.update(&buffer[..count]);
        sha256.update(&buffer[..count]);
    }
    let digest: [u8; 32] = sha256.finalize().into();
    if digest != offer.sha256 {
        return Err(CheckError::Checksum);
    }
    // Finalizing checks the installer bytes against the signature authenticated at check time.
    verifier.finalize().map_err(|_| CheckError::Signature)
}

async fn fetch_offer(
    client: &Client,
    current: &str,
    feed: LeagueFeedIdentity,
) -> Result<Option<DownloadOffer>, CheckError> {
    let response = manifest_request(client, feed.url)
        .send()
        .await
        .map_err(request_error)?;
    let manifest = bounded_manifest(response).await?;
    parse_manifest(&manifest, current, feed, LEAGUE_PUBLIC_KEY)
}

fn select_beta_update(
    stable: Result<Option<DownloadOffer>, CheckError>,
    beta: Result<Option<DownloadOffer>, CheckError>,
) -> Result<Option<DownloadOffer>, CheckError> {
    match (stable, beta) {
        (Ok(Some(stable)), Ok(Some(beta))) => {
            let beta_is_newer =
                compare_league_versions(&beta.update.version, &stable.update.version)
                    .map_err(CheckError::Manifest)?
                    .is_gt();
            Ok(Some(if beta_is_newer { beta } else { stable }))
        }
        (Ok(Some(offer)), _) | (_, Ok(Some(offer))) => Ok(Some(offer)),
        // A channel can have no published release yet.
        (Ok(None), Ok(None) | Err(CheckError::Status(404)))
        | (Err(CheckError::Status(404)), Ok(None)) => Ok(None),
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}

fn manifest_request(client: &Client, url: &str) -> RequestBuilder {
    client
        .get(url)
        .header(ACCEPT, "application/json")
        .header(ACCEPT_ENCODING, "identity")
        .header(CACHE_CONTROL, "no-cache")
}

async fn bounded_manifest(mut response: Response) -> Result<Vec<u8>, CheckError> {
    if response.status() != StatusCode::OK {
        return Err(CheckError::Status(response.status().as_u16()));
    }
    // Hyper bounds the HTTP/1 parser. Apply a smaller application limit before reading the body.
    let header_bytes: usize = response
        .headers()
        .iter()
        .map(|(name, value)| name.as_str().len() + value.as_bytes().len() + 4)
        .sum();
    if header_bytes > HEADER_LIMIT {
        return Err(CheckError::HeadersTooLarge);
    }
    let length = response.content_length().unwrap_or_default();
    if length > BODY_LIMIT as u64 {
        return Err(CheckError::BodyTooLarge);
    }
    let mut body = Vec::with_capacity(length as usize);
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if chunk.len() > BODY_LIMIT - body.len() {
            return Err(CheckError::BodyTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn parse_manifest(
    body: &[u8],
    current: &str,
    feed: LeagueFeedIdentity,
    key: &str,
) -> Result<Option<DownloadOffer>, CheckError> {
    let payload =
        serde_json::from_slice(body).map_err(|_| CheckError::Manifest(UpdateError::Manifest))?;
    let Some(update) =
        league_update_from_feed(&payload, current, feed).map_err(CheckError::Manifest)?
    else {
        return Ok(None);
    };
    let key = decode_tauri_text(key.trim()).ok_or(CheckError::Configuration)?;
    let public_key = PublicKey::decode(&key).map_err(|_| CheckError::Configuration)?;
    let signature_text = payload["signature"]
        .as_str()
        .and_then(decode_tauri_text)
        .ok_or(CheckError::Signature)?;
    let signature = Signature::decode(&signature_text).map_err(|_| CheckError::Signature)?;
    // This rejects legacy or incompatible records early. Artifact verification also needs the bytes.
    public_key
        .verify_stream(&signature)
        .map_err(|_| CheckError::Signature)?;
    let filename = format!("MaxGameStudioLeague_{}_x64-setup.exe", update.version);
    // Tauri v2.11.4 includes the basename in the signed comment. Reject mismatched package names
    // before offering a download, including a Beta signature relabeled as a stable release.
    let expected = format!("file:{filename}");
    let mut fields = signature
        .trusted_comment()
        .split('\t')
        .filter(|field| field.starts_with("file:"));
    if fields.next() != Some(expected.as_str()) || fields.next().is_some() {
        return Err(CheckError::Signature);
    }
    verify_signed_comment(&key, &signature_text, signature.trusted_comment())?;
    let mut sha256 = [0; 32];
    hex::decode_to_slice(payload["sha256"].as_str().unwrap_or_default(), &mut sha256)
        .map_err(|_| CheckError::Manifest(UpdateError::Manifest))?;
    Ok(Some(DownloadOffer {
        update,
        filename,
        public_key,
        signature,
        sha256,
    }))
}

fn verify_signed_comment(key: &str, signature: &str, comment: &str) -> Result<(), CheckError> {
    fn record<const N: usize>(line: Option<&str>) -> Result<[u8; N], CheckError> {
        STANDARD
            .decode(line.ok_or(CheckError::Signature)?)
            .map_err(|_| CheckError::Signature)?
            .try_into()
            .map_err(|_| CheckError::Signature)
    }

    let public_key = record::<42>(key.lines().nth(1))?;
    let mut lines = signature.lines();
    let file_signature = record::<74>(lines.nth(1))?;
    let global_signature = record::<64>(lines.nth(1))?;
    // Minisign signs the 64-byte file signature followed by the trusted comment.
    let mut message = file_signature[10..].to_vec();
    message.extend_from_slice(comment.as_bytes());
    UnparsedPublicKey::new(&ED25519, &public_key[10..])
        .verify(&message, &global_signature)
        .map_err(|_| CheckError::Signature)
}

fn decode_tauri_text(value: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(value).ok()?).ok()
}

fn request_error(error: reqwest::Error) -> CheckError {
    if error.is_timeout() {
        CheckError::TimedOut
    } else {
        CheckError::Transport
    }
}

#[cfg(test)]
#[path = "updater_tests.rs"]
mod tests;
