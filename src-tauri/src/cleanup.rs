use super::filesystem;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub volume: u32,
    pub file_index: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    pub identity: Identity,
    pub bytes: u64,
    pub links: u32,
}

pub fn protected_file_path(path: &Path) -> bool {
    let parts = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect::<Vec<_>>();
    if parts.iter().any(|part| {
        matches!(
            part.as_str(),
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "system volume information"
                | "$recycle.bin"
                | "recovery"
                | ".git"
                | ".ssh"
                | ".aws"
                | ".kube"
        )
    }) {
        return true;
    }
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "package.json"
            | "package-lock.json"
            | "cargo.toml"
            | "cargo.lock"
            | "composer.json"
            | "composer.lock"
            | "pyproject.toml"
            | "requirements.txt"
            | "go.mod"
            | "go.sum"
            | ".env"
            | ".npmrc"
            | "credentials"
            | "auth.json"
    ) || name.starts_with(".env.")
    {
        return true;
    }
    [
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".php", ".py", ".go", ".java", ".cs", ".c", ".cpp",
        ".h", ".hpp", ".swift", ".dart", ".rb", ".vue", ".svelte", ".db", ".sqlite", ".sqlite3",
        ".pem", ".key", ".pfx", ".p12", ".kdbx",
    ]
    .iter()
    .any(|suffix| name.ends_with(suffix))
}

#[cfg(windows)]
pub fn file_identity(path: &Path) -> Result<FileIdentity, String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES,
    };
    if protected_file_path(path) {
        return Err("This file is protected from DevSweep cleanup".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_file() || super::is_reparse_point(&meta) {
        return Err("This target is not a regular file".into());
    }
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| error.to_string())?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if info.dwFileAttributes & 0x400 != 0 {
        return Err("File became a reparse point".into());
    }
    Ok(FileIdentity {
        identity: Identity {
            volume: info.dwVolumeSerialNumber,
            file_index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        },
        bytes: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        links: info.nNumberOfLinks,
    })
}

#[cfg(not(windows))]
pub fn file_identity(_path: &Path) -> Result<FileIdentity, String> {
    Err("File cleanup is only available on Windows".into())
}

pub fn validate_file_target(path: &Path, expected: FileIdentity) -> Result<(), String> {
    let canonical = fs::canonicalize(path).map_err(|error| error.to_string())?;
    if canonical != path {
        return Err("The file changed location after scanning".into());
    }
    if file_identity(path)? != expected {
        return Err("The file changed after scanning".into());
    }
    if expected.links != 1 {
        return Err("Hard-linked files require separate review".into());
    }
    Ok(())
}

pub fn identity(path: &Path) -> Result<Identity, String> {
    let meta = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_dir() || super::is_reparse_point(&meta) {
        return Err("The cleanup target is no longer a real directory".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|error| error.to_string())?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if info.dwFileAttributes & 0x400 != 0 {
            return Err("The cleanup target became a reparse point".into());
        }
        Ok(Identity {
            volume: info.dwVolumeSerialNumber,
            file_index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        })
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Recycle Bin cleanup is only available on Windows".into())
    }
}

pub fn validate_target(path: &Path, expected: Identity, category: &str) -> Result<(), String> {
    validate_target_identity(path, expected)?;
    inspect_descendants(path, category)
}

pub fn validate_target_identity(path: &Path, expected: Identity) -> Result<(), String> {
    let canonical = fs::canonicalize(path).map_err(|error| error.to_string())?;
    if canonical != path {
        return Err("The cleanup target changed location after scanning".into());
    }
    if identity(path)? != expected {
        return Err("The cleanup target changed after scanning".into());
    }
    Ok(())
}

#[cfg(windows)]
pub fn confirm_recycle(path: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
    };
    let message = format!(
        "Move this folder to the Recycle Bin?\n\n{}\n\nThis does not immediately free disk space.",
        super::display_path(path)
    );
    let wide: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "DevSweep cleanup confirmation"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let answer = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    if answer == IDYES {
        Ok(())
    } else {
        Err("Cleanup was not confirmed".into())
    }
}

#[cfg(windows)]
pub fn confirm_recycle_folder(
    path: &Path,
    category: &str,
    logical_bytes: u64,
    consequence: &str,
) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
    };
    let size = if logical_bytes >= 1024_u64.pow(3) {
        format!("{:.2} GiB", logical_bytes as f64 / 1024.0_f64.powi(3))
    } else if logical_bytes >= 1024_u64.pow(2) {
        format!("{:.1} MiB", logical_bytes as f64 / 1024.0_f64.powi(2))
    } else if logical_bytes >= 1024 {
        format!("{:.1} KiB", logical_bytes as f64 / 1024.0)
    } else {
        format!("{logical_bytes} bytes")
    };
    let message = format!(
        "Move this folder to the Recycle Bin?\n\nCategory: {category}\nPath: {}\nLogical size: {size}\n\n{consequence}.\n\nThis usually does not immediately free disk space. You can restore it from the Recycle Bin.",
        super::display_path(path),
    );
    let wide: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "DevSweep Recycle Bin confirmation"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let answer = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    if answer == IDYES {
        Ok(())
    } else {
        Err("Cleanup was not confirmed".into())
    }
}

#[cfg(not(windows))]
pub fn confirm_recycle_folder(
    _path: &Path,
    _category: &str,
    _logical_bytes: u64,
    _consequence: &str,
) -> Result<(), String> {
    Err("Recycle Bin cleanup is only available on Windows".into())
}

#[cfg(not(windows))]
pub fn confirm_recycle(_path: &Path) -> Result<(), String> {
    Err("Recycle Bin cleanup is only available on Windows".into())
}

#[cfg(windows)]
pub fn confirm_permanent_file(path: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
    };
    let message = format!(
        "Permanently delete this file?\n\n{}\n\nThis cannot be undone. Use No to keep it.",
        super::display_path(path)
    );
    let wide: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "DevSweep permanent deletion"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let answer = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    if answer == IDYES {
        Ok(())
    } else {
        Err("Permanent deletion was not confirmed".into())
    }
}

#[cfg(not(windows))]
pub fn confirm_permanent_file(_path: &Path) -> Result<(), String> {
    Err("Permanent deletion is only available on Windows".into())
}

#[cfg(windows)]
pub fn delete_file_permanently(path: &Path, expected: FileIdentity) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES,
    };
    validate_file_target(path, expected)?;
    let file = fs::OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| error.to_string())?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let actual = FileIdentity {
        identity: Identity {
            volume: info.dwVolumeSerialNumber,
            file_index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        },
        bytes: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        links: info.nNumberOfLinks,
    };
    if info.dwFileAttributes & 0x400 != 0 || actual != expected {
        return Err("The file changed immediately before deletion".into());
    }
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }
    drop(file);
    if path.exists() {
        return Err("The file is still present; deletion may be pending on another handle".into());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn delete_file_permanently(_path: &Path, _expected: FileIdentity) -> Result<(), String> {
    Err("Permanent deletion is only available on Windows".into())
}

fn protected_name(name: &str, generated_project_artifact: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        ".git"
            | ".env"
            | ".ssh"
            | ".aws"
            | ".kube"
            | ".npmrc"
            | "credentials"
            | "id_rsa"
            | "id_ed25519"
            | "auth.json"
    ) || lower.starts_with(".env.")
        || [
            ".db", ".sqlite", ".sqlite3", ".pem", ".key", ".pfx", ".p12", ".kdbx",
        ]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
        || (!generated_project_artifact
            && [
                ".doc", ".docx", ".xlsx", ".pptx", ".pdf", ".jpg", ".jpeg", ".png", ".mp4", ".mov",
                ".psd", ".blend", ".wav", ".mp3", ".zip", ".7z",
            ]
            .iter()
            .any(|suffix| lower.ends_with(suffix)))
}

fn inspect_descendants(root: &Path, category: &str) -> Result<(), String> {
    let generated_project_artifact = matches!(
        category,
        "JavaScript dependencies"
            | "Next.js build cache"
            | "Rust build output"
            | "Composer dependencies"
            | "Python virtual environment"
    );
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in
            filesystem::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?
        {
            let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
            let meta = entry.metadata().map_err(|error| error.to_string())?;
            if meta.is_reparse() {
                return Err(format!("Reparse point found at {}", entry.path().display()));
            }
            if protected_name(&entry.name, generated_project_artifact) {
                return Err(format!(
                    "Protected file or folder found at {}",
                    entry.path().display()
                ));
            }
            if meta.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
        FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    };
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
        .map_err(|error| error.to_string())?;
    let _apartment = Apartment;
    let operation: IFileOperation =
        unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| error.to_string())?;
    unsafe {
        operation.SetOperationFlags(
            FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT,
        )
    }
    .map_err(|error| error.to_string())?;
    let shell_path = PathBuf::from(super::display_path(path));
    let wide: Vec<u16> = shell_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
        .map_err(|error| format!("Create Shell item: {error}"))?;
    unsafe { operation.DeleteItem(&item, None) }.map_err(|error| error.to_string())?;
    unsafe { operation.PerformOperations() }.map_err(|error| error.to_string())?;
    if unsafe { operation.GetAnyOperationsAborted() }
        .map_err(|error| error.to_string())?
        .as_bool()
    {
        return Err("Recycle Bin operation was aborted".into());
    }
    if path.exists() {
        return Err("The folder is still present after the Recycle Bin operation".into());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn move_to_recycle_bin(_path: &Path) -> Result<(), String> {
    Err("Recycle Bin cleanup is only available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fn fixture() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "devsweep-cleanup-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::canonicalize(dir).unwrap()
    }
    #[cfg(windows)]
    #[test]
    fn accepts_clean_fixture_and_rejects_replaced_target() {
        let root = fixture();
        let target = root.join("cache");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("data.bin"), b"123").unwrap();
        let expected = identity(&target).unwrap();
        validate_target(&target, expected, "npm cache").unwrap();
        fs::remove_dir_all(&target).unwrap();
        fs::create_dir(&target).unwrap();
        assert!(validate_target(&target, expected, "npm cache").is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn rejects_protected_descendant() {
        let root = fixture();
        fs::create_dir(root.join("cache")).unwrap();
        let target = root.join("cache");
        let expected = identity(&target).unwrap();
        fs::write(target.join(".env"), b"SECRET=fixture").unwrap();
        validate_target_identity(&target, expected).unwrap();
        assert!(validate_target(&target, expected, "npm cache").is_err());
        fs::remove_file(target.join(".env")).unwrap();
        fs::write(target.join("personal-photo.jpg"), b"fixture").unwrap();
        assert!(validate_target(&target, expected, "npm cache").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn generated_dependency_assets_do_not_block_recycle_review() {
        let root = fixture();
        let target = root.join("node_modules");
        let report = target.join("pngjs/coverage/lcov-report");
        fs::create_dir_all(&report).unwrap();
        fs::write(report.join("favicon.png"), b"fixture icon").unwrap();
        let expected = identity(&target).unwrap();
        validate_target(&target, expected, "JavaScript dependencies").unwrap();
        fs::write(report.join(".env"), b"SECRET=fixture").unwrap();
        assert!(validate_target(&target, expected, "JavaScript dependencies").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn deletes_only_the_verified_fixture_file() {
        let root = fixture();
        let file = root.join("large.tmp");
        fs::write(&file, b"fixture bytes").unwrap();
        let expected = file_identity(&file).unwrap();
        assert_eq!(expected.links, 1);
        validate_file_target(&file, expected).unwrap();
        delete_file_permanently(&file, expected).unwrap();
        assert!(!file.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn rejects_stale_and_protected_file_targets() {
        let root = fixture();
        let file = root.join("large.tmp");
        fs::write(&file, b"before").unwrap();
        let expected = file_identity(&file).unwrap();
        fs::write(&file, b"after change").unwrap();
        assert!(validate_file_target(&file, expected).is_err());
        assert!(file_identity(&root.join(".env")).is_err());
        assert!(file_identity(&root.join("source.ts")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "moves an isolated empty fixture folder into the Windows Recycle Bin"]
    fn recycles_isolated_fixture() {
        let root = fixture();
        let target = root.join("cache");
        fs::create_dir(&target).unwrap();
        let expected = identity(&target).unwrap();
        validate_target(&target, expected, "npm cache").unwrap();
        move_to_recycle_bin(&target).unwrap();
        assert!(!target.exists());
        fs::remove_dir_all(root).unwrap();
    }
}
