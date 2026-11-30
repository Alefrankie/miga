//! Shell thumbnails and the window chrome: taskbar progress, title bar colors, icon.

/// A decoded thumbnail: top-down rows of BGRA pixels.
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Windows' own thumbnail of a file or folder, at most `size` pixels, or its icon when
/// `icon_only` is set. Initialises COM on the calling thread, so call it from a thread of
/// its own.
#[cfg(windows)]
pub fn thumbnail(path: &std::path::Path, size: i32, icon_only: bool) -> Option<Thumbnail> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{
            Foundation::SIZE,
            Graphics::Gdi::{BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HGDIOBJ, ReleaseDC},
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT},
        },
        core::PCWSTR,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: COM init for this thread; repeated calls are harmless (S_FALSE).
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    let factory: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }.ok()?;
    let flags = if icon_only { SIIGBF_ICONONLY } else { SIIGBF_RESIZETOFIT };
    // SAFETY: valid interface; the returned bitmap is deleted below.
    let bitmap = unsafe { factory.GetImage(SIZE { cx: size, cy: size }, flags) }.ok()?;
    let mut info = BITMAP::default();
    // SAFETY: `info` is a BITMAP buffer of the size passed.
    let got = unsafe { GetObjectW(HGDIOBJ(bitmap.0), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _)) };
    let (w, h) = (info.bmWidth, info.bmHeight.abs());
    let mut out = None;
    if got != 0 && w > 0 && h > 0 {
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        // SAFETY: screen DC released below; `pixels` holds w*h 32-bit pixels as requested.
        let lines = unsafe {
            let dc = GetDC(None);
            let n = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as *mut _), &mut header, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            n
        };
        if lines > 0 {
            // Bitmaps without an alpha channel come back fully transparent.
            if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            }
            out = Some(Thumbnail { width: w as u32, height: h as u32, bgra: pixels });
        }
    }
    // SAFETY: the bitmap came from GetImage and is ours to delete, once.
    let _ = unsafe { DeleteObject(HGDIOBJ(bitmap.0)) };
    out
}

#[cfg(not(windows))]
pub fn thumbnail(_: &std::path::Path, _: i32, _: bool) -> Option<Thumbnail> {
    None
}

/// Taskbar button progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    None,
    Indeterminate,
    Value(u64, u64),
}

/// The window's taskbar button, for progress. Create and use it on the UI thread.
#[cfg(windows)]
pub struct Taskbar {
    list: windows::Win32::UI::Shell::ITaskbarList3,
    hwnd: windows::Win32::Foundation::HWND,
}

#[cfg(windows)]
impl Taskbar {
    pub fn new(hwnd: isize) -> Option<Taskbar> {
        use windows::Win32::{
            Foundation::HWND,
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::Shell::{ITaskbarList3, TaskbarList},
        };
        // SAFETY: standard shell object creation; COM is initialised on the UI thread.
        let list: ITaskbarList3 = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }.ok()?;
        // SAFETY: required once before use.
        unsafe { list.HrInit() }.ok()?;
        Some(Taskbar { list, hwnd: HWND(hwnd as *mut _) })
    }

    pub fn set(&self, progress: Progress) {
        use windows::Win32::UI::Shell::{TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL};
        // SAFETY: `hwnd` is this window's handle, valid while the window lives.
        unsafe {
            let _ = match progress {
                Progress::None => self.list.SetProgressState(self.hwnd, TBPF_NOPROGRESS),
                Progress::Indeterminate => self.list.SetProgressState(self.hwnd, TBPF_INDETERMINATE),
                Progress::Value(done, total) => {
                    let _ = self.list.SetProgressState(self.hwnd, TBPF_NORMAL);
                    self.list.SetProgressValue(self.hwnd, done, total.max(1))
                }
            };
        }
    }
}

#[cfg(not(windows))]
pub struct Taskbar;

#[cfg(not(windows))]
impl Taskbar {
    pub fn new(_: isize) -> Option<Taskbar> {
        None
    }
    pub fn set(&self, _: Progress) {}
}

/// Colors the native title bar like the app: dark flag, background and text (0xRRGGBB).
#[cfg(windows)]
pub fn caption(hwnd: isize, dark: bool, background: u32, text: u32) {
    use windows::Win32::{Foundation::HWND, Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute}};
    let hwnd = HWND(hwnd as *mut _);
    // COLORREF is 0x00BBGGRR.
    let bgr = |c: u32| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
    let set = |attr: i32, value: u32| {
        // SAFETY: `value` is a 4-byte attribute value that outlives the call.
        let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(attr), &value as *const u32 as *const _, 4) };
    };
    set(20, u32::from(dark)); // DWMWA_USE_IMMERSIVE_DARK_MODE
    set(35, bgr(background)); // DWMWA_CAPTION_COLOR
    set(36, bgr(text)); // DWMWA_TEXT_COLOR
}

#[cfg(not(windows))]
pub fn caption(_: isize, _: bool, _: u32, _: u32) {}

/// Shows the executable's own icon (resource 1) on the window and its taskbar button.
#[cfg(windows)]
pub fn use_exe_icon(hwnd: isize) {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
            },
        },
        core::PCWSTR,
    };
    // SAFETY: handle of this executable; resource 1 is the icon compiled by build.rs.
    let Ok(module) = (unsafe { GetModuleHandleW(PCWSTR::null()) }) else { return };
    for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        // SAFETY: plain metric query.
        let px = unsafe { GetSystemMetrics(metric) };
        // MAKEINTRESOURCE(1): a resource id passed in the pointer, never dereferenced as one.
        #[expect(clippy::manual_dangling_ptr, reason = "MAKEINTRESOURCE encodes the id 1 as a pointer")]
        let id = PCWSTR(1 as *const u16);
        // SAFETY: `id` names resource 1 of this module; shared icons are owned by the system.
        let icon = unsafe { LoadImageW(Some(module.into()), id, IMAGE_ICON, px, px, LR_SHARED) };
        if let Ok(icon) = icon {
            // SAFETY: WM_SETICON with a valid icon handle for this window.
            unsafe { SendMessageW(HWND(hwnd as *mut _), WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize))) };
        }
    }
}

#[cfg(not(windows))]
pub fn use_exe_icon(_: isize) {}
