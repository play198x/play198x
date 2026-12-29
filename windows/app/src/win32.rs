//! The few things only Windows' older interface can do. They need unsafe code,
//! so it is all in here.

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_PIPE_BUSY, HANDLE, HWND};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows_core::HSTRING;

/// Far more than Windows would ever select at once.
const LONGEST: u64 = 1 << 20;

/// Be the copy of the app that opens files for all the others. `open` hears of
/// them on another thread. This is false if there is one already.
pub fn listen(name: &str, open: impl Fn(Vec<PathBuf>) + Send + 'static) -> bool {
    // SAFETY: the name outlives the call, and there are no other pointers.
    let pipe = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(address(name)),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            4096,
            0,
            None,
        )
    };
    if pipe.is_invalid() {
        return false;
    }
    // SAFETY: the pipe has just been made, and nothing else owns it.
    let pipe = File::from(unsafe { OwnedHandle::from_raw_handle(pipe.0) });
    std::thread::spawn(move || {
        let handle = HANDLE(pipe.as_raw_handle());
        loop {
            // It also fails when someone got here first, which is fine.
            // SAFETY: `pipe` keeps the handle open for as long as this runs.
            let _ = unsafe { ConnectNamedPipe(handle, None) };
            let mut bytes = Vec::new();
            if (&pipe).take(LONGEST).read_to_end(&mut bytes).is_ok() {
                open(decode(&bytes));
            }
            // SAFETY: as above.
            let _ = unsafe { DisconnectNamedPipe(handle) };
        }
    });
    true
}

/// Give files to the copy that is listening. With none, it opens a new window.
pub fn hand_over(name: &str, paths: &[PathBuf]) -> io::Result<()> {
    // Or Windows would leave the new window behind the others.
    // SAFETY: it takes no pointers.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let mut tries = 0;
    let mut pipe = loop {
        match OpenOptions::new().write(true).open(address(name)) {
            Ok(pipe) => break pipe,
            // Explorer starts one copy for each file, all at once.
            Err(error) if tries < 100 && error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error),
        }
    };
    pipe.write_all(&encode(paths))
}

fn address(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

/// Each path ends with a zero, which no path can contain.
fn encode(paths: &[PathBuf]) -> Vec<u8> {
    let ended = |path: &PathBuf| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    paths
        .iter()
        .flat_map(ended)
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn decode(bytes: &[u8]) -> Vec<PathBuf> {
    let units: Vec<u16> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|it| u16::from_le_bytes(*it))
        .collect();
    units
        .split(|it| *it == 0)
        .filter(|it| !it.is_empty())
        .map(|it| OsString::from_wide(it).into())
        .collect()
}

/// Ask the reader for files, in front of the window with this handle. There are
/// none if they change their mind.
pub fn choose_files(window: isize) -> Vec<PathBuf> {
    // The dialog needs a thread of its own kind.
    std::thread::spawn(move || {
        // SAFETY: this thread is new, and this is matched below.
        let started = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // SAFETY: COM has started on this thread.
        let paths = unsafe { show_dialog(HWND(window as *mut _)) }.unwrap_or_default();
        if started.is_ok() {
            // SAFETY: everything the dialog made has been dropped.
            unsafe { CoUninitialize() };
        }
        paths
    })
    .join()
    .unwrap_or_default()
}

/// # Safety
///
/// COM must have started on this thread.
unsafe fn show_dialog(window: HWND) -> windows_core::Result<Vec<PathBuf>> {
    // SAFETY: COM has started, and Windows checks the window's handle itself.
    let items = unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(options | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM)?;
        dialog.Show(Some(window))?;
        dialog.GetResults()?
    };
    let mut paths = Vec::new();
    // SAFETY: the name is a string that Windows made for us to free.
    unsafe {
        for index in 0..items.GetCount()? {
            let name = items.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            paths.push(Path::new(&OsString::from_wide(name.as_wide())).to_owned());
            CoTaskMemFree(Some(name.0.cast()));
        }
    }
    Ok(paths)
}
