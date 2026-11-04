//! Native folder picker that never blocks the egui frame.
//!
//! The previous implementation called `rfd::FileDialog::pick_folder()` synchronously from
//! inside `update()`. On Windows the dialog needs the calling thread's message pump and the
//! winit event loop is already running on that thread, so the explorer window could be
//! swallowed (or appear behind the app) and clicking "Add a folder for the agent" looked
//! completely dead.
//!
//! The dialog is now opened on a dedicated worker thread that owns its own COM apartment and
//! pumps messages itself. The UI only polls a channel, so no frame is ever blocked.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// A folder picker running off the UI thread.
pub struct FolderPicker {
    rx: Receiver<Option<String>>,
}

impl FolderPicker {
    /// Opens the system folder picker in the background.
    pub fn spawn(title: String) -> Self {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("mashflow-folder-picker".to_string())
            .spawn(move || {
                let picked = pick_folder_blocking(title);
                // The UI may have moved on (screen change, app closing); ignore the error.
                let _ = tx.send(picked);
            })
            .ok();
        Self { rx }
    }

    /// Returns `Some(Some(path))` once a folder was chosen, `Some(None)` if the user
    /// cancelled, and `None` while the dialog is still open.
    pub fn poll(&self) -> Option<Option<String>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            // The worker died without answering: treat it as a cancellation so the UI never
            // waits forever.
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

/// Runs the blocking folder picker on a worker thread. Tries the native Windows dialog first
/// (it is the real Explorer experience the user expects) and falls back to `rfd` if it is unavailable.
pub fn pick_folder_blocking(title: String) -> Option<String> {
    #[cfg(windows)]
    {
        if let Some(folder) = windows_pick_folder(&title) {
            return Some(folder);
        }
    }
    rfd::FileDialog::new()
        .set_title(title)
        .pick_folder()
        .map(|path| path.to_string_lossy().into_owned())
}

/// Runs a multi-file picker on a worker thread so the UI event loop is never blocked.
pub fn pick_files_blocking(title: String) -> Vec<std::path::PathBuf> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        let com_ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().is_ok() };
        let files = rfd::FileDialog::new()
            .set_title(title)
            .pick_files()
            .unwrap_or_default();
        if com_ready {
            unsafe { CoUninitialize() };
        }
        return files;
    }
    #[cfg(not(windows))]
    {
        rfd::FileDialog::new()
            .set_title(title)
            .pick_files()
            .unwrap_or_default()
    }
}

/// Opens the real Explorer "select a folder" dialog through `IFileOpenDialog`.
///
/// `SHCreateItemFromParsingName` + `FOS_PICKFOLDERS` is what the shell itself uses, so the
/// window is a genuine Explorer window with Quick Access, search and preview.
#[cfg(windows)]
fn windows_pick_folder(title: &str) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, IShellItem, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
        FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    // Each worker thread must initialise COM for itself; STA is required by the shell dialogs.
    let com_ready = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .is_ok()
    };
    if !com_ready {
        return None;
    }
    // Guarantees `CoUninitialize` runs on every return path.
    struct ComGuard;
    impl Drop for ComGuard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }
    let _guard = ComGuard;

    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;

        // `FOS_PICKFOLDERS` is what turns the file dialog into a folder picker.
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
            .ok()?;

        if !title.is_empty() {
            let wide = HSTRING::from(title);
            let _ = dialog.SetTitle(PCWSTR(wide.as_ptr()));
        }
        // No owner window: the dialog is owned by the worker thread, which keeps it on top of
        // the app instead of letting it be hidden behind it.
        let _: HWND = HWND(std::ptr::null_mut());
        dialog.Show(None).ok()?;

        let item: IShellItem = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const core::ffi::c_void));
        path.filter(|value| !value.trim().is_empty())
    }
}
