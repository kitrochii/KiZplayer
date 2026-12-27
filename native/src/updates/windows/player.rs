use std::{
    ffi::OsString,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    },
};

pub(super) struct Player(OwnedHandle);

impl Player {
    pub(super) fn open(pid: u32, exe: &Path) -> Result<Self, &'static str> {
        if pid == 0 || pid == std::process::id() {
            return Err("pid");
        }
        let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            return Err("pid");
        }
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        let mut path = vec![0u16; 32_768];
        let mut size = path.len() as u32;
        let found = unsafe {
            QueryFullProcessImageNameW(
                handle.as_raw_handle(),
                PROCESS_NAME_WIN32,
                path.as_mut_ptr(),
                &mut size,
            )
        };
        if found == 0 {
            return Err("pid");
        }
        let actual = PathBuf::from(OsString::from_wide(&path[..size as usize]));
        if actual.canonicalize().map_err(|_| "pid")? != exe.canonicalize().map_err(|_| "pid")? {
            return Err("pid");
        }
        Ok(Self(handle))
    }

    pub(super) fn wait(&self, timeout_ms: u32) -> Result<(), &'static str> {
        let status = unsafe { WaitForSingleObject(self.0.as_raw_handle(), timeout_ms) };
        if status != WAIT_OBJECT_0 {
            return Err("exit");
        }
        Ok(())
    }
}
