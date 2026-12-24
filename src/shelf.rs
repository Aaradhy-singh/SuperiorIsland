pub use superior_core::shelf::{FileShelf, MAX_SHELF_ITEMS, ShelfItem};

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{BOOL, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DoDragDrop, IDropSource, IDropSource_Impl,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    Common::ITEMIDLIST, ILCreateFromPathW, ILFree, SHCreateDataObject,
};
use windows::core::{HRESULT, PCWSTR, implement};

#[implement(IDropSource)]
struct ShelfDropSource;

impl IDropSource_Impl for ShelfDropSource_Impl {
    fn QueryContinueDrag(&self, escape_pressed: BOOL, key_state: MODIFIERKEYS_FLAGS) -> HRESULT {
        // Cannot panic: inspects Copy BOOL/bitflags and returns fixed HRESULT constants.
        const MK_LBUTTON_FLAG: u32 = 0x0001;
        const S_OK_RAW: HRESULT = HRESULT(0);
        const DRAGDROP_S_DROP_RAW: HRESULT = HRESULT(0x0004_0100u32 as i32);
        const DRAGDROP_S_CANCEL_RAW: HRESULT = HRESULT(0x0004_0101u32 as i32);
        if escape_pressed.as_bool() {
            return DRAGDROP_S_CANCEL_RAW;
        }
        if (key_state.0 & MK_LBUTTON_FLAG) == 0 {
            return DRAGDROP_S_DROP_RAW;
        }
        S_OK_RAW
    }

    fn GiveFeedback(&self, _dw_effect: DROPEFFECT) -> HRESULT {
        // Cannot panic: returns a fixed HRESULT constant.
        const DRAGDROP_S_USEDEFAULTCURSORS_RAW: HRESULT = HRESULT(0x0004_0102u32 as i32);
        DRAGDROP_S_USEDEFAULTCURSORS_RAW
    }
}

/// Starts a native Windows OLE file drag-out operation (caller thread must hold `OleInitialize`).
pub fn start_file_drag(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let pidl: *mut ITEMIDLIST = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        if pidl.is_null() {
            return false;
        }
        let pidl_ref = [pidl as *const ITEMIDLIST];
        let data_res: windows::core::Result<IDataObject> =
            SHCreateDataObject(None, Some(&pidl_ref), None);
        ILFree(Some(pidl));
        let Ok(data_obj) = data_res else {
            return false;
        };
        let drop_src: IDropSource = ShelfDropSource.into();
        let mut effect = DROPEFFECT::default();
        let _ = POINTL::default();
        DoDragDrop(&data_obj, &drop_src, DROPEFFECT_COPY, &mut effect).is_ok()
    }
}
