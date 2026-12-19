use crate::settings::{BackdropMaterial, OverlayShape};
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, BeginPaint, CombineRgn, CreateRectRgn, CreateRoundRectRgn, EndPaint, FillRect,
    GetStockObject, HBRUSH, HRGN, PAINTSTRUCT, RGN_AND, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow, WM_ERASEBKGND, WM_PAINT,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, s, w};

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const ACCENT_FLAG_ALL_BORDERS: u32 = 0x10;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

const BACKDROP_CLASS: PCWSTR = w!("SuperiorIslandBackdropWindow");

#[derive(Clone, Copy)]
pub struct BackdropSyncSpec {
    pub overlay_hwnd: HWND,
    pub rect: RECT,
    pub dpi: u32,
    pub shape: OverlayShape,
    pub material: BackdropMaterial,
    pub tint_rgb: u32,
    pub visible: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct AppliedGeometry {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    radius_px: i32,
    material: BackdropMaterial,
    tint_rgb: u32,
}

/// Manages an unowned mouse-transparent companion window for DWM blur/acrylic behind the overlay.
pub struct BackdropManager {
    hwnd: isize,
    last: Option<AppliedGeometry>,
}

impl BackdropManager {
    pub fn create(hinstance: windows::Win32::Foundation::HINSTANCE) -> Option<Self> {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(backdrop_wnd_proc),
            hInstance: hinstance,
            lpszClassName: BACKDROP_CLASS,
            ..Default::default()
        };
        unsafe { RegisterClassExW(&wc) };

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                BACKDROP_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                hinstance,
                None,
            )
        }
        .ok()?;

        Some(Self {
            hwnd: hwnd.0 as isize,
            last: None,
        })
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut c_void)
    }

    pub fn sync(&mut self, spec: BackdropSyncSpec) {
        if self.hwnd == 0 {
            return;
        }
        let hwnd = self.hwnd();
        if !spec.visible || spec.material == BackdropMaterial::None {
            if self.last.is_some() {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                self.last = None;
            }
            return;
        }

        let width = (spec.rect.right - spec.rect.left).max(1);
        let height = (spec.rect.bottom - spec.rect.top).max(1);
        let radius_px = crate::render::scale_for_dpi(spec.shape.corner_radius_dip(), spec.dpi)
            .min(height / 2)
            .min(width / 2)
            .max(0);
        let next = AppliedGeometry {
            x: spec.rect.left,
            y: spec.rect.top,
            width,
            height,
            radius_px,
            material: spec.material,
            tint_rgb: spec.tint_rgb,
        };

        let material_changed = self
            .last
            .is_none_or(|prev| prev.material != spec.material || prev.tint_rgb != spec.tint_rgb);
        let size_changed = self.last.is_none_or(|prev| {
            prev.width != width || prev.height != height || prev.radius_px != radius_px
        });

        if material_changed {
            apply_composition_attribute(hwnd, spec.material, spec.tint_rgb, 48);
        }

        if size_changed {
            let diam = radius_px * 2;
            unsafe {
                let rgn: HRGN = if diam > 0 && spec.shape == OverlayShape::Notch {
                    let rounded =
                        CreateRoundRectRgn(0, -radius_px, width + 1, height + 1, diam, diam);
                    let bounds = CreateRectRgn(0, 0, width + 1, height + 1);
                    let combined = CreateRectRgn(0, 0, 0, 0);
                    let _ = CombineRgn(combined, rounded, bounds, RGN_AND);
                    let _ = windows::Win32::Graphics::Gdi::DeleteObject(rounded);
                    let _ = windows::Win32::Graphics::Gdi::DeleteObject(bounds);
                    combined
                } else if diam > 0 {
                    CreateRoundRectRgn(0, 0, width + 1, height + 1, diam, diam)
                } else {
                    CreateRectRgn(0, 0, width + 1, height + 1)
                };
                if !rgn.is_invalid() && SetWindowRgn(hwnd, rgn, true) == 0 {
                    let _ = windows::Win32::Graphics::Gdi::DeleteObject(rgn);
                }
            }
        }

        if self.last != Some(next) {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    spec.overlay_hwnd,
                    next.x,
                    next.y,
                    next.width,
                    next.height,
                    SWP_NOACTIVATE,
                );
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
            self.last = Some(next);
        }
    }
}

impl Drop for BackdropManager {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = DestroyWindow(self.hwnd());
            }
            self.hwnd = 0;
        }
    }
}

/// Computes `(accent_state, accent_flags, abgr_gradient)` for `SetWindowCompositionAttribute`.
pub fn accent_policy_params(
    material: BackdropMaterial,
    tint_rgb: u32,
    tint_alpha: u8,
) -> (u32, u32, u32) {
    match material {
        BackdropMaterial::None => (ACCENT_DISABLED, 0, 0),
        BackdropMaterial::Blur => (ACCENT_ENABLE_BLURBEHIND, ACCENT_FLAG_ALL_BORDERS, 0),
        BackdropMaterial::Acrylic => {
            let r = (tint_rgb >> 16) & 0xFF;
            let g = (tint_rgb >> 8) & 0xFF;
            let b = tint_rgb & 0xFF;
            let alpha = tint_alpha.max(1) as u32;
            let abgr = (alpha << 24) | (b << 16) | (g << 8) | r;
            (
                ACCENT_ENABLE_ACRYLICBLURBEHIND,
                ACCENT_FLAG_ALL_BORDERS,
                abgr,
            )
        }
    }
}

fn apply_composition_attribute(
    hwnd: HWND,
    material: BackdropMaterial,
    tint_rgb: u32,
    tint_alpha: u8,
) {
    let Ok(user32) = (unsafe { GetModuleHandleW(w!("user32.dll")) }) else {
        return;
    };
    let Some(proc_addr) = (unsafe { GetProcAddress(user32, s!("SetWindowCompositionAttribute")) })
    else {
        return;
    };
    let set_attr: SetWindowCompositionAttributeFn = unsafe { std::mem::transmute(proc_addr) };
    let (accent_state, accent_flags, gradient_color) =
        accent_policy_params(material, tint_rgb, tint_alpha);

    let mut policy = AccentPolicy {
        accent_state,
        accent_flags,
        gradient_color,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: (&mut policy as *mut AccentPolicy).cast(),
        cb_data: std::mem::size_of::<AccentPolicy>(),
    };
    unsafe {
        let _ = set_attr(hwnd, &mut data);
    }
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let brush = HBRUSH(GetStockObject(BLACK_BRUSH).0);
                let _ = FillRect(hdc, &ps.rcPaint, brush);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

#[cfg(test)]
mod tests {
    use super::accent_policy_params;
    use crate::settings::BackdropMaterial;

    #[test]
    fn accent_policy_encodes_abgr_gradient_for_acrylic() {
        assert_eq!(
            accent_policy_params(BackdropMaterial::None, 0x112233, 128),
            (0, 0, 0)
        );
        assert_eq!(
            accent_policy_params(BackdropMaterial::Blur, 0x112233, 128),
            (3, 0x10, 0)
        );
        let (state, flags, abgr) = accent_policy_params(BackdropMaterial::Acrylic, 0x112233, 0x90);
        assert_eq!(state, 4);
        assert_eq!(flags, 0x10);
        assert_eq!(abgr, 0x90332211);
    }
}
