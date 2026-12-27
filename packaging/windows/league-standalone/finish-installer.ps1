#Requires -Version 5.1
[CmdletBinding()]
param(
  [Parameter(Mandatory)][ValidateRange(1, 2147483647)][int]$InstallerPid,
  [Parameter(Mandatory)][string]$ReadyEvent
)

$ErrorActionPreference = 'Stop'
if ($ReadyEvent -cne ('Local\HKsLGT.Cleanup.' + $InstallerPid.ToString([Globalization.CultureInfo]::InvariantCulture))) {
  exit 1
}

try {
  Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using Microsoft.Win32.SafeHandles;

public static class HKsLGTInstallerCleanup
{
    private const uint InspectAndWait = 0x00101000; // SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION
    private const uint WaitTimeout = 258;
    private const uint GenericRead = 0x80000000;
    private const uint DeleteAccess = 0x00010000;
    private const uint ReadAttributes = 0x00000080;
    private const uint OpenExisting = 3;
    private const uint OpenReparsePoint = 0x00200000;
    private const uint DiskFileType = 1;
    private const int FileDispositionInfo = 4;
    private const FileAttributes UnsafeFileAttributes =
        FileAttributes.Directory | FileAttributes.ReparsePoint | FileAttributes.Device;
    private const string SetupProduct = "MaxGameStudio League";

    [StructLayout(LayoutKind.Sequential)]
    private struct FileInformation
    {
        public FileAttributes Attributes;
        public System.Runtime.InteropServices.ComTypes.FILETIME Created;
        public System.Runtime.InteropServices.ComTypes.FILETIME Accessed;
        public System.Runtime.InteropServices.ComTypes.FILETIME Written;
        public uint VolumeSerial;
        public uint SizeHigh;
        public uint SizeLow;
        public uint LinkCount;
        public uint IndexHigh;
        public uint IndexLow;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern SafeWaitHandle OpenProcess(uint access, bool inheritHandle, int processId);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool QueryFullProcessImageName(SafeWaitHandle process, uint flags,
        StringBuilder path, ref uint length);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint WaitForSingleObject(SafeWaitHandle handle, uint milliseconds);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetExitCodeProcess(SafeWaitHandle process, out uint exitCode);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern uint GetDriveType(string root);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle CreateFile(string path, uint access, FileShare share,
        IntPtr security, uint disposition, uint flags, IntPtr template);

    [DllImport("kernel32.dll")]
    private static extern uint GetFileType(SafeFileHandle file);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetFileInformationByHandle(SafeFileHandle file, out FileInformation information);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern uint GetFinalPathNameByHandle(SafeFileHandle file, StringBuilder path,
        uint length, uint flags);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern SafeFileHandle ReOpenFile(SafeFileHandle file, uint access, FileShare share, uint flags);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetFileInformationByHandle(SafeFileHandle file, int informationClass,
        ref byte information, uint length);

    public static bool Finish(int installerPid, string readyEvent)
    {
        using (EventWaitHandle ready = EventWaitHandle.OpenExisting(readyEvent,
            System.Security.AccessControl.EventWaitHandleRights.Modify))
        using (SafeWaitHandle process = OpenProcess(InspectAndWait, false, installerPid))
        {
            if (process.IsInvalid)
                throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot inspect the setup process.");

            StringBuilder image = new StringBuilder(32768);
            uint length = (uint)image.Capacity;
            if (!QueryFullProcessImageName(process, 0, image, ref length))
                throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot identify the setup executable.");

            string imagePath = image.ToString();
            if (!IsLocalExecutable(imagePath))
                throw new IOException("Setup is not an ordinary local executable.");

            // NSIS has its own executable open while it waits for the ready signal.
            using (SafeFileHandle opened = CreateFile(imagePath, GenericRead, FileShare.Read | FileShare.Delete,
                IntPtr.Zero, OpenExisting, OpenReparsePoint, IntPtr.Zero))
            {
                if (opened.IsInvalid || !IsOrdinaryFile(opened))
                    throw new Win32Exception(Marshal.GetLastWin32Error(), "Cannot pin the setup executable.");
                using (FileStream pinned = new FileStream(opened, FileAccess.Read))
                {
                    string originalPath = FinalPath(pinned.SafeFileHandle);
                    if (!String.Equals(originalPath, @"\\?\" + imagePath, StringComparison.OrdinalIgnoreCase) ||
                        !HasSetupMetadata(imagePath))
                        throw new IOException("The pinned file did not match the setup executable.");
                    if (WaitForSingleObject(process, 0) != WaitTimeout || !ready.Set())
                        throw new IOException("Setup did not wait for the ready signal.");

                    uint exitCode;
                    if (WaitForSingleObject(process, 60000) != 0 ||
                        !GetExitCodeProcess(process, out exitCode) || exitCode != 0)
                        return false;

                    // Request deletion of the pinned object. Disallow other delete/rename handles
                    // before checking its name again and setting the disposition.
                    using (SafeFileHandle deletion = ReOpenFile(pinned.SafeFileHandle, DeleteAccess | ReadAttributes, FileShare.Read, 0))
                    {
                        if (deletion.IsInvalid)
                            throw new Win32Exception(Marshal.GetLastWin32Error());
                        if (!IsOrdinaryFile(deletion) ||
                            !String.Equals(FinalPath(deletion), originalPath, StringComparison.Ordinal))
                            throw new IOException("The pinned setup path changed.");
                        byte deleteFile = 1;
                        if (!SetFileInformationByHandle(deletion, FileDispositionInfo, ref deleteFile, 1))
                            throw new Win32Exception(Marshal.GetLastWin32Error());
                        return true;
                    }
                }
            }
        }
    }

    private static bool IsLocalExecutable(string path)
    {
        if (!Regex.IsMatch(path, @"\A[A-Za-z]:\\") || path.IndexOf(':', 2) >= 0 ||
            !String.Equals(Path.GetExtension(path), ".exe", StringComparison.OrdinalIgnoreCase))
            return false;

        uint drive = GetDriveType(Path.GetPathRoot(path));
        if (drive != 2 && drive != 3) // DRIVE_REMOVABLE or DRIVE_FIXED
            return false;

        for (string directory = Path.GetDirectoryName(path); directory != null;
            directory = Path.GetDirectoryName(directory))
        {
            if ((File.GetAttributes(directory) & FileAttributes.ReparsePoint) != 0)
                return false;
        }
        return true;
    }

    private static bool IsOrdinaryFile(SafeFileHandle file)
    {
        FileInformation attributes;
        return GetFileType(file) == DiskFileType && GetFileInformationByHandle(file, out attributes) &&
            (attributes.Attributes & UnsafeFileAttributes) == 0 && attributes.LinkCount == 1;
    }

    private static string FinalPath(SafeFileHandle file)
    {
        StringBuilder path = new StringBuilder(32768);
        uint length = GetFinalPathNameByHandle(file, path, (uint)path.Capacity, 0);
        return length != 0 && length < path.Capacity ? path.ToString() : null;
    }

    private static bool HasSetupMetadata(string path)
    {
        FileVersionInfo version = FileVersionInfo.GetVersionInfo(path);
        return version.ProductName == SetupProduct && version.FileDescription == SetupProduct &&
            version.CompanyName == "MaxGameStudio" && version.FileVersion == version.ProductVersion &&
            version.ProductVersion != null &&
            Regex.IsMatch(version.ProductVersion, @"\A[0-9]+\.[0-9]+\.[0-9]+(?:-beta\.[0-9]+)?\z");
    }
}
'@

  if ([HKsLGTInstallerCleanup]::Finish($InstallerPid, $ReadyEvent)) { exit 0 }
} catch {
  Write-Verbose $_.Exception.Message
}
exit 1
