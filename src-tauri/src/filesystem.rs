use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub is_dir: bool,
    pub is_reparse: bool,
}

pub struct EntryMetadata {
    bytes: u64,
    is_dir: bool,
    is_reparse: bool,
}
impl EntryMetadata {
    pub fn len(&self) -> u64 {
        self.bytes
    }
    pub fn is_dir(&self) -> bool {
        self.is_dir
    }
    pub fn is_file(&self) -> bool {
        !self.is_dir
    }
    pub fn is_reparse(&self) -> bool {
        self.is_reparse
    }
}
impl Entry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }
    pub fn file_name(&self) -> OsString {
        OsString::from(&self.name)
    }
    pub fn metadata(&self) -> io::Result<EntryMetadata> {
        Ok(EntryMetadata {
            bytes: self.bytes,
            is_dir: self.is_dir,
            is_reparse: self.is_reparse,
        })
    }
}

#[cfg(windows)]
pub fn read_dir(path: &Path) -> io::Result<Vec<io::Result<Entry>>> {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
        WIN32_FIND_DATAW,
    };

    let pattern = path.join("*");
    let wide: Vec<u16> = pattern
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut data = WIN32_FIND_DATAW::default();
    let mut handle = unsafe {
        FindFirstFileExW(
            wide.as_ptr(),
            FindExInfoBasic,
            (&mut data as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            std::ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    if handle == INVALID_HANDLE_VALUE && unsafe { GetLastError() } == ERROR_INVALID_PARAMETER {
        handle = unsafe {
            FindFirstFileExW(
                wide.as_ptr(),
                FindExInfoBasic,
                (&mut data as *mut WIN32_FIND_DATAW).cast(),
                FindExSearchNameMatch,
                std::ptr::null(),
                0,
            )
        };
    }
    if handle == INVALID_HANDLE_VALUE {
        let error = unsafe { GetLastError() };
        return if error == ERROR_FILE_NOT_FOUND {
            Ok(Vec::new())
        } else {
            Err(io::Error::from_raw_os_error(error as i32))
        };
    }
    let mut entries = Vec::new();
    let result = loop {
        let len = data
            .cFileName
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(data.cFileName.len());
        let name = OsString::from_wide(&data.cFileName[..len]);
        if name != "." && name != ".." {
            let is_dir = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
            let is_reparse = data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
            entries.push(Ok(Entry {
                path: path.join(&name),
                name: name.to_string_lossy().into_owned(),
                bytes: (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow),
                is_dir,
                is_reparse,
            }));
        }
        if unsafe { FindNextFileW(handle, &mut data) } == 0 {
            let error = unsafe { GetLastError() };
            break if error == ERROR_NO_MORE_FILES {
                Ok(entries)
            } else {
                Err(io::Error::from_raw_os_error(error as i32))
            };
        }
    };
    unsafe { FindClose(handle) };
    result
}

#[cfg(not(windows))]
pub fn read_dir(path: &Path) -> io::Result<Vec<io::Result<Entry>>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(path)? {
        match entry {
            Ok(entry) => match std::fs::symlink_metadata(entry.path()) {
                Ok(metadata) => entries.push(Ok(Entry {
                    path: entry.path(),
                    name: entry.file_name().to_string_lossy().into_owned(),
                    bytes: metadata.len(),
                    is_dir: metadata.is_dir(),
                    is_reparse: metadata.file_type().is_symlink(),
                })),
                Err(error) => entries.push(Err(error)),
            },
            Err(error) => entries.push(Err(error)),
        }
    }
    Ok(entries)
}
