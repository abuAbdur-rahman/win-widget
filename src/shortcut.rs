use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, KF_FLAG_CREATE, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{Interface, PCWSTR};

pub fn is_installed() -> bool {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let path = PathBuf::from(local).join("Programs/DeskTiles/desktiles.exe");
    std::env::current_exe().is_ok_and(|exe| exe == path)
}

pub fn create() -> Result<(), Box<dyn std::error::Error>> {
    let exe = std::env::current_exe()?;
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = save_shortcut(&exe);
    unsafe { CoUninitialize() };
    result.map_err(Into::into)
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn save_shortcut(exe: &Path) -> windows::core::Result<()> {
    unsafe {
        let folder = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_CREATE, None)?;
        let programs = PathBuf::from(OsString::from_wide(folder.as_wide()));
        CoTaskMemFree(Some(folder.as_ptr().cast()));
        let destination = programs.join("DeskTiles (Portable).lnk");
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let target = wide(exe);
        link.SetPath(PCWSTR(target.as_ptr()))?;
        link.SetIconLocation(PCWSTR(target.as_ptr()), 0)?;
        if let Some(directory) = exe.parent() {
            link.SetWorkingDirectory(PCWSTR(wide(directory).as_ptr()))?;
        }
        link.cast::<IPersistFile>()?
            .Save(PCWSTR(wide(&destination).as_ptr()), true)
    }
}
