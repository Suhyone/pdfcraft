//! Start a native "drag these files" operation from the window, so a file made on the spot (the
//! selected pages as a PDF) can be dropped into an Explorer folder, as the old q_pen editor does.
//!
//! This is the only crate in the workspace that uses `unsafe`: OLE's drag source is a COM
//! interface, which has no safe wrapper in the dependency tree. It does nothing else. Other
//! platforms get an error that says so.
#![cfg_attr(not(windows), forbid(unsafe_code))]
#![cfg_attr(windows, allow(unsafe_code))]

use std::path::Path;

/// How a drag ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The files were dropped on a target that took them.
    Dropped,
    /// Escape, or released over nothing that takes files.
    Cancelled,
}

/// Drag `path` out of the window until the mouse button is released. Blocks meanwhile; call it
/// while the left button is held down.
#[cfg(not(windows))]
pub fn drag_file(_path: &Path) -> Result<Outcome, String> {
    Err("dragging a file out of the window is only available on Windows".to_string())
}

#[cfg(windows)]
pub fn drag_file(path: &Path) -> Result<Outcome, String> {
    win::drag_file(path)
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK};
    use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
    use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize};
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{ILClone, ILFindLastID, ILRemoveLastID, SHCreateDataObject, SHParseDisplayName};
    use windows::core::{BOOL, HRESULT, PCWSTR, implement};

    use super::Outcome;

    #[implement(IDropSource)]
    struct Source;

    #[allow(non_snake_case)]
    impl IDropSource_Impl for Source_Impl {
        fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
            if fescapepressed.as_bool() {
                DRAGDROP_S_CANCEL
            } else if grfkeystate.0 & MK_LBUTTON.0 == 0 {
                DRAGDROP_S_DROP
            } else {
                S_OK
            }
        }

        fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    pub fn drag_file(path: &Path) -> Result<Outcome, String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // SAFETY: every pointer passed is valid for the call: `wide` is NUL-terminated and outlives
        // it; the item ID lists are owned here and freed once, after the drag ends.
        unsafe {
            // winit has started OLE already; a second call just says so.
            let _ = OleInitialize(None);
            let mut full: *mut ITEMIDLIST = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut full, 0, None).map_err(|e| e.message())?;
            let parent = ILClone(full);
            let result = (|| {
                if parent.is_null() {
                    return Err("couldn't prepare the file to drag".to_string());
                }
                let child = ILFindLastID(full);
                let _ = ILRemoveLastID(Some(parent));
                let data: IDataObject = SHCreateDataObject(Some(parent), Some(&[child.cast_const()]), None).map_err(|e| e.message())?;
                let source: IDropSource = Source.into();
                let mut effect = DROPEFFECT(0);
                let hr = DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect);
                if hr == DRAGDROP_S_DROP {
                    Ok(Outcome::Dropped)
                } else if hr == DRAGDROP_S_CANCEL {
                    Ok(Outcome::Cancelled)
                } else {
                    Err(hr.message())
                }
            })();
            CoTaskMemFree(Some(full.cast_const().cast()));
            if !parent.is_null() {
                CoTaskMemFree(Some(parent.cast_const().cast()));
            }
            result
        }
    }
}
