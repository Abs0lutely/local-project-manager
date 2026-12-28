//! Explorer browsing of a metadata-verified ordinary local item. No command
//! line, file association invocation, or file payload access.
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED},
    UI::Shell::{
        Common::ITEMIDLIST, SHGetPathFromIDListEx, SHOpenFolderAndSelectItems, SHParseDisplayName,
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    },
};

#[derive(Debug)]
pub enum BrowseError {
    Changed,
    Failed,
}

struct ComApartment;
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(self.0.cast()) }
    }
}

/// The caller must retain the metadata lease through this call. Recheck the
/// drive mapping before parsing and again before handing the Shell its ID list.
pub fn browse(path: &str, file: bool, still_local: impl Fn() -> bool) -> Result<(), BrowseError> {
    if path.contains('\0') {
        return Err(BrowseError::Changed);
    }
    if unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } < 0 {
        return Err(BrowseError::Failed);
    }
    let _com = ComApartment;
    let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
    if !still_local() {
        return Err(BrowseError::Changed);
    }
    let mut raw = null_mut();
    let result = unsafe { SHParseDisplayName(wide.as_ptr(), null_mut(), &mut raw, 0, null_mut()) };
    let pidl = Pidl(raw);
    if result < 0 || pidl.0.is_null() {
        return Err(BrowseError::Failed);
    }
    let mut resolved = vec![0u16; 32768];
    if unsafe { SHGetPathFromIDListEx(pidl.0, resolved.as_mut_ptr(), resolved.len() as u32, 0) }
        == 0
    {
        return Err(BrowseError::Failed);
    }
    let len = resolved
        .iter()
        .position(|c| *c == 0)
        .ok_or(BrowseError::Failed)?;
    let resolved = String::from_utf16(&resolved[..len]).map_err(|_| BrowseError::Failed)?;
    let resolved = resolved.strip_prefix(r"\\?\").unwrap_or(&resolved);
    if !resolved.eq_ignore_ascii_case(path) || !still_local() {
        return Err(BrowseError::Changed);
    }
    if file {
        // cidl=0 with a complete item PIDL opens its parent and selects it.
        if unsafe { SHOpenFolderAndSelectItems(pidl.0, 0, null(), 0) } < 0 {
            return Err(BrowseError::Failed);
        }
    } else {
        let explore: Vec<_> = "explore".encode_utf16().chain([0]).collect();
        let mut request = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_IDLIST | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
            lpVerb: explore.as_ptr(),
            lpIDList: pidl.0.cast(),
            nShow: 1, // SW_SHOWNORMAL
            ..Default::default()
        };
        if unsafe { ShellExecuteExW(&mut request) } == 0 {
            return Err(BrowseError::Failed);
        }
    }
    Ok(())
}
