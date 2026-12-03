#[cfg(not(standalone_test))]
use serde::Serialize;

#[cfg_attr(not(standalone_test), derive(Serialize))]
#[cfg_attr(not(standalone_test), serde(rename_all = "camelCase"))]
pub struct DriveInfo {
    pub path: String,
    pub filesystem: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

pub fn free_space_for(path: &std::path::Path) -> Option<u64> {
    let display = crate::scanner::display_path(path);
    let drive = display.get(..2)?;
    drives()
        .into_iter()
        .find(|item| item.path.starts_with(drive))
        .map(|item| item.free_bytes)
}

#[cfg(windows)]
pub fn drives() -> Vec<DriveInfo> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetDiskFreeSpaceExW(
            root: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
        fn GetVolumeInformationW(
            root: *const u16,
            name: *mut u16,
            name_size: u32,
            serial: *mut u32,
            max_component: *mut u32,
            flags: *mut u32,
            filesystem: *mut u16,
            filesystem_size: u32,
        ) -> i32;
    }
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();
    for index in 0..26u32 {
        if mask & (1 << index) == 0 {
            continue;
        }
        let letter = (b'A' + index as u8) as char;
        let path = format!("{letter}:\\");
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
            continue;
        }
        let mut free = 0u64;
        let mut total = 0u64;
        let mut fs_name = [0u16; 64];
        let space_ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), std::ptr::null_mut(), &mut total, &mut free)
        };
        if space_ok == 0 {
            continue;
        }
        let fs_ok = unsafe {
            GetVolumeInformationW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs_name.as_mut_ptr(),
                fs_name.len() as u32,
            )
        };
        let filesystem = if fs_ok != 0 {
            String::from_utf16_lossy(
                &fs_name[..fs_name
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(fs_name.len())],
            )
        } else {
            "Unknown".into()
        };
        drives.push(DriveInfo {
            path,
            filesystem,
            total_bytes: total,
            free_bytes: free,
        });
    }
    drives
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn reports_system_drive() {
        let drives = drives();
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let drive = drives
            .iter()
            .find(|drive| drive.path.starts_with(&system))
            .expect("system drive");
        assert!(drive.total_bytes > 0);
        assert!(drive.total_bytes >= drive.free_bytes);
        assert!(!drive.filesystem.is_empty());
    }
}

#[cfg(not(windows))]
pub fn drives() -> Vec<DriveInfo> {
    Vec::new()
}
