//! Windows: screen sharing as the Electron app does it, without the web
//! view's own picker and without its "… is sharing your screen" bar.
//!
//! The page asks for a screen (`getDisplayMedia`, see bridge.js); the app
//! lists the screens and windows with a small picture of each, the page's own
//! picker asks which one, and the app captures it itself (Windows.Graphics.
//! Capture, no yellow border). Each picture goes to the page through memory
//! both share (a WebView2 shared buffer, three slots in turn) and becomes a
//! frame of a video track the page made. The page sends it at the size the
//! chosen quality asks for: WebRTC scales a frame to its display size.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewWindow};

use windows::core::{IInspectable, Interface};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Environment12, ICoreWebView2SharedBuffer, ICoreWebView2_17,
    COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_ONLY,
};

/// The highest frame rate a share is captured at: 120 for level 3 servers
/// (1080p · 120 FPS); a screen refreshing slower gives fewer frames
pub const MAX_FPS: u32 = 120;

/// Slots the frames go into in turn: the page copies a frame out as soon as
/// it hears of it, two more frames are written before that slot is reused
const SLOTS: usize = 3;
/// Before the slots: for each, the number of the frame in it (0 while it is
/// being written), so the page can tell a frame that changed under it
const HEADER: usize = 64;

/// Something that can be shared, as the page's picker shows it
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// "screen:<monitor>" or "window:<window>"
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    /// A small picture of it (PNG data URL)
    pub thumbnail: Option<String>,
    /// Windows: the app's icon (PNG data URL)
    pub image: Option<String>,
}

// --- the list -------------------------------------------------------------

mod list {
    use super::Source;
    use base64::Engine;
    use std::mem::{size_of, zeroed};
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const THUMB_W: i32 = 320;
    const THUMB_H: i32 = 180;
    const MAX_WINDOWS: usize = 40;
    /// PrintWindow: what the window's content really shows (GPU-drawn too)
    const PW_RENDERFULLCONTENT: u32 = 2;
    const PW_CLIENTONLY: u32 = 1;

    unsafe extern "system" fn each_monitor(
        m: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data as *mut Vec<(HMONITOR, RECT)>);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(m, &mut info) != 0 {
            list.push((m, info.rcMonitor));
        }
        1
    }

    unsafe extern "system" fn each_window(hwnd: HWND, data: LPARAM) -> BOOL {
        let list = &mut *(data as *mut Vec<HWND>);
        if list.len() < MAX_WINDOWS && shareable(hwnd) {
            list.push(hwnd);
        }
        1
    }

    /// A window someone would share: on screen, titled, a main window of
    /// another app (not this one, not a tool palette, not the desktop)
    unsafe fn shareable(hwnd: HWND) -> bool {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }
        if !GetWindow(hwnd, GW_OWNER).is_null() {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW != 0 && ex & WS_EX_APPWINDOW == 0 {
            return false;
        }
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut _,
            4,
        ) == 0
            && cloaked != 0
        {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == GetCurrentProcessId() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), 64).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return false;
        }
        let mut r: RECT = zeroed();
        GetWindowRect(hwnd, &mut r);
        r.right - r.left > 40 && r.bottom - r.top > 40
    }

    unsafe fn title(hwnd: HWND) -> String {
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 256).max(0) as usize;
        String::from_utf16_lossy(&buf[..n])
            .trim()
            .chars()
            .take(160)
            .collect()
    }

    /// A 32-bit top-down picture to draw into
    unsafe fn dib(dc: HDC, w: i32, h: i32) -> Option<(HBITMAP, *mut u8)> {
        let mut bi: BITMAPINFO = zeroed();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        (!bmp.is_null() && !bits.is_null()).then_some((bmp, bits as *mut u8))
    }

    fn png_url(rgba: &[u8], w: u32, h: u32, alpha: bool) -> Option<String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(if alpha {
                png::ColorType::Rgba
            } else {
                png::ColorType::Rgb
            });
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            let mut writer = enc.write_header().ok()?;
            let data: Vec<u8> = if alpha {
                rgba.to_vec()
            } else {
                rgba.as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[0], p[1], p[2]])
                    .collect()
            };
            writer.write_image_data(&data).ok()?;
        }
        Some(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(out)
        ))
    }

    /// BGRA as GDI draws it, to RGBA
    fn to_rgba(bits: *const u8, w: i32, h: i32) -> Vec<u8> {
        let len = (w * h * 4) as usize;
        let mut v = unsafe { std::slice::from_raw_parts(bits, len) }.to_vec();
        for p in v.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        v
    }

    /// The area (x, y, w, h) of `src`, shrunk into 320 × 180 keeping its shape
    unsafe fn thumbnail(src: HDC, x: i32, y: i32, w: i32, h: i32) -> Option<String> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let scale = (THUMB_W as f64 / w as f64)
            .min(THUMB_H as f64 / h as f64)
            .min(1.0);
        let tw = ((w as f64 * scale).round() as i32).max(1);
        let th = ((h as f64 * scale).round() as i32).max(1);
        let dc = CreateCompatibleDC(src);
        let Some((bmp, bits)) = dib(src, tw, th) else {
            DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bmp as HGDIOBJ);
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
        let ok = StretchBlt(dc, 0, 0, tw, th, src, x, y, w, h, SRCCOPY) != 0;
        GdiFlush();
        let url = ok
            .then(|| png_url(&to_rgba(bits, tw, th), tw as u32, th as u32, false))
            .flatten();
        SelectObject(dc, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(dc);
        url
    }

    unsafe fn window_thumbnail(hwnd: HWND) -> Option<String> {
        let mut r: RECT = zeroed();
        GetClientRect(hwnd, &mut r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let full = dib(screen, w, h);
        ReleaseDC(std::ptr::null_mut(), screen);
        let Some((bmp, _)) = full else {
            DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bmp as HGDIOBJ);
        let url = if PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT | PW_CLIENTONLY) != 0 {
            thumbnail(dc, 0, 0, w, h)
        } else {
            None
        };
        SelectObject(dc, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(dc);
        url
    }

    unsafe fn window_icon(hwnd: HWND) -> Option<String> {
        let mut icon: usize = 0;
        for kind in [ICON_BIG, ICON_SMALL2] {
            if icon == 0 {
                SendMessageTimeoutW(
                    hwnd,
                    WM_GETICON,
                    kind as usize,
                    0,
                    SMTO_ABORTIFHUNG,
                    50,
                    &mut icon,
                );
            }
        }
        if icon == 0 {
            icon = GetClassLongPtrW(hwnd, GCLP_HICON);
        }
        if icon == 0 {
            return None;
        }
        icon_url(icon as HICON)
    }

    /// An icon drawn at 32 × 32, as a PNG data URL
    pub unsafe fn icon_url(icon: HICON) -> Option<String> {
        const S: i32 = 32;
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let made = dib(screen, S, S);
        ReleaseDC(std::ptr::null_mut(), screen);
        let Some((bmp, bits)) = made else {
            DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bmp as HGDIOBJ);
        let drawn = DrawIconEx(dc, 0, 0, icon, S, S, 0, std::ptr::null_mut(), DI_NORMAL) != 0;
        GdiFlush();
        let mut rgba = to_rgba(bits, S, S);
        // an icon without an alpha channel: what was drawn is solid
        if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            for p in rgba.as_chunks_mut::<4>().0 {
                if p[0] != 0 || p[1] != 0 || p[2] != 0 {
                    p[3] = 255;
                }
            }
        }
        let url = drawn
            .then(|| png_url(&rgba, S as u32, S as u32, true))
            .flatten();
        SelectObject(dc, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(dc);
        url
    }

    /// Screens first (the system's order), then the windows front to back
    pub fn sources() -> Vec<Source> {
        let mut out = Vec::new();
        unsafe {
            let mut monitors: Vec<(HMONITOR, RECT)> = Vec::new();
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(each_monitor),
                &mut monitors as *mut _ as LPARAM,
            );
            let screen = GetDC(std::ptr::null_mut());
            for (i, (m, r)) in monitors.iter().enumerate() {
                out.push(Source {
                    id: format!("screen:{}", *m as isize),
                    kind: "screen",
                    name: format!("Screen {}", i + 1),
                    thumbnail: thumbnail(screen, r.left, r.top, r.right - r.left, r.bottom - r.top),
                    image: None,
                });
            }
            ReleaseDC(std::ptr::null_mut(), screen);

            let mut windows: Vec<HWND> = Vec::new();
            EnumWindows(Some(each_window), &mut windows as *mut _ as LPARAM);
            for hwnd in windows {
                out.push(Source {
                    id: format!("window:{}", hwnd as isize),
                    kind: "window",
                    name: title(hwnd),
                    thumbnail: window_thumbnail(hwnd),
                    image: window_icon(hwnd),
                });
            }
        }
        out
    }
}

pub use list::sources;

// --- the capture ----------------------------------------------------------

/// What the frame handler needs, behind one lock (frames come one at a time)
struct Frames {
    session: u32,
    window: WebviewWindow,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    d3d: IDirect3DDevice,
    /// The staging copy the processor reads from
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    /// The size the pool was made for
    pool_size: SizeInt32,
    /// Shared with the page
    buffer: Option<Buffer>,
    next_slot: usize,
    seq: u32,
    /// Frames are dropped between these
    interval: Duration,
    last: Option<Instant>,
}

/// The shared memory and where it is (the COM object is only touched on the
/// web view's thread)
struct Buffer {
    object: Shared,
    ptr: usize,
    slot_bytes: usize,
}

struct Shared(ICoreWebView2SharedBuffer);
// SAFETY: created, posted and closed on the web view's thread only (through
// with_webview); other threads only write into its memory through `ptr`
unsafe impl Send for Shared {}

impl Shared {
    fn close(&self) {
        unsafe {
            let _ = self.0.Close();
        }
    }
}

// SAFETY: the D3D11 device is free-threaded; its immediate context is only
// used under the `Frames` lock, by one thread at a time
unsafe impl Send for Frames {}

struct Capture {
    session: u32,
    capture: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    frames: Arc<Mutex<Frames>>,
}

static CURRENT: Mutex<Option<Capture>> = Mutex::new(None);
static NEXT_SESSION: AtomicU32 = AtomicU32::new(1);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub session: u32,
    pub width: i32,
    pub height: i32,
    pub surface: &'static str,
}

fn item_for(id: &str) -> windows::core::Result<(GraphicsCaptureItem, &'static str)> {
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let bad = || windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG);
    unsafe {
        if let Some(m) = id.strip_prefix("screen:") {
            let m: isize = m.parse().map_err(|_| bad())?;
            Ok((
                interop.CreateForMonitor(HMONITOR(m as *mut c_void))?,
                "monitor",
            ))
        } else if let Some(w) = id.strip_prefix("window:") {
            let w: isize = w.parse().map_err(|_| bad())?;
            Ok((interop.CreateForWindow(HWND(w as *mut c_void))?, "window"))
        } else {
            Err(bad())
        }
    }
}

fn device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext, IDirect3DDevice)> {
    let mut device = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    let device =
        device.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    let context =
        context.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    let dxgi: IDXGIDevice = device.cast()?;
    let d3d: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
    Ok((device, context, d3d))
}

/// Runs `f` on the web view's thread and waits for its answer (never call
/// from that thread)
fn on_webview<T: Send + 'static>(
    w: &WebviewWindow,
    f: impl FnOnce(&webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller) -> Option<T>
        + Send
        + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    w.with_webview(move |wv| {
        let _ = tx.send(f(&wv.controller()));
    })
    .ok()?;
    rx.recv_timeout(Duration::from_secs(5)).ok().flatten()
}

/// New shared memory for frames up to `w × h`, handed to the page
fn new_buffer(window: &WebviewWindow, session: u32, w: u32, h: u32) -> Option<Buffer> {
    let slot_bytes = (w as usize) * (h as usize) * 4;
    let size = HEADER + SLOTS * slot_bytes;
    on_webview(window, move |controller| unsafe {
        let core = controller.CoreWebView2().ok()?;
        let env: ICoreWebView2Environment12 = {
            let core2: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2 =
                core.cast().ok()?;
            core2.Environment().ok()?.cast().ok()?
        };
        let buffer = env.CreateSharedBuffer(size as u64).ok()?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        buffer.Buffer(&mut ptr).ok()?;
        if ptr.is_null() {
            return None;
        }
        std::ptr::write_bytes(ptr, 0, HEADER);
        let core17: ICoreWebView2_17 = core.cast().ok()?;
        let info = serde_json::json!({
            "zrzurScreen": session,
            "slots": SLOTS,
            "slotBytes": slot_bytes,
            "header": HEADER,
        })
        .to_string();
        core17
            .PostSharedBufferToScript(
                &buffer,
                COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_ONLY,
                &windows_core::HSTRING::from(info),
            )
            .ok()?;
        Some(Buffer {
            object: Shared(buffer),
            ptr: ptr as usize,
            slot_bytes,
        })
    })
}

fn close_buffer(window: &WebviewWindow, buffer: Buffer) {
    let object = buffer.object;
    let _ = window.with_webview(move |_| object.close());
}

impl Frames {
    fn take(
        &mut self,
        frame: &Direct3D11CaptureFrame,
        pool: &Direct3D11CaptureFramePool,
    ) -> windows::core::Result<()> {
        let size = frame.ContentSize()?;
        if size.Width != self.pool_size.Width || size.Height != self.pool_size.Height {
            // the window changed size: the pool follows (this frame is cut)
            if size.Width > 0 && size.Height > 0 {
                pool.Recreate(
                    &self.d3d,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    size,
                )?;
                self.pool_size = size;
            }
        }
        let now = Instant::now();
        if let Some(last) = self.last {
            // a little early is fine: the system's frame times jitter
            if now.duration_since(last) + Duration::from_millis(4) < self.interval {
                return Ok(());
            }
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        let w = (size.Width.max(1) as u32).min(desc.Width);
        let h = (size.Height.max(1) as u32).min(desc.Height);
        // even sizes: video encoders want them
        let (w, h) = ((w & !1).max(2), (h & !1).max(2));

        let staging = match &self.staging {
            Some((t, sw, sh)) if *sw == desc.Width && *sh == desc.Height => t.clone(),
            _ => {
                let mut sd = desc;
                sd.Usage = D3D11_USAGE_STAGING;
                sd.BindFlags = 0;
                sd.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                sd.MiscFlags = 0;
                sd.MipLevels = 1;
                sd.ArraySize = 1;
                let mut t = None;
                unsafe { self.device.CreateTexture2D(&sd, None, Some(&mut t))? };
                let t = t.ok_or_else(|| {
                    windows::core::Error::from(windows::Win32::Foundation::E_FAIL)
                })?;
                self.staging = Some((t.clone(), desc.Width, desc.Height));
                t
            }
        };
        unsafe { self.context.CopyResource(&staging, &texture) };

        // room for this size in the shared memory, or new memory
        let need = (w as usize) * (h as usize) * 4;
        if self
            .buffer
            .as_ref()
            .map(|b| b.slot_bytes < need)
            .unwrap_or(true)
        {
            if let Some(old) = self.buffer.take() {
                close_buffer(&self.window, old);
            }
            // a little larger than now, so a window grown a bit fits
            let (bw, bh) = (w + w / 8, h + h / 8);
            self.buffer = new_buffer(&self.window, self.session, bw, bh);
        }
        let Some(buffer) = &self.buffer else {
            return Ok(());
        };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?
        };
        self.seq = self.seq.wrapping_add(1).max(1);
        let slot = self.next_slot;
        self.next_slot = (slot + 1) % SLOTS;
        unsafe {
            let base = buffer.ptr as *mut u8;
            let mark = base.add(slot * 4) as *mut u32;
            mark.write_volatile(0);
            let dst = base.add(HEADER + slot * buffer.slot_bytes);
            let row = (w * 4) as usize;
            for y in 0..h as usize {
                std::ptr::copy_nonoverlapping(
                    (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                    dst.add(y * row),
                    row,
                );
            }
            std::sync::atomic::fence(Ordering::Release);
            mark.write_volatile(self.seq);
            self.context.Unmap(&staging, 0);
        }
        self.last = Some(now);

        let message = serde_json::json!({
            "zrzurFrame": self.session,
            "slot": slot,
            "seq": self.seq,
            "width": w,
            "height": h,
        })
        .to_string();
        let _ = self.window.with_webview(move |wv| unsafe {
            if let Ok(core) = wv.controller().CoreWebView2() {
                let _ = core.PostWebMessageAsJson(&windows_core::HSTRING::from(message));
            }
        });
        Ok(())
    }
}

/// Starts capturing `id` for the page (one share at a time: a new one ends
/// the last)
/// The icon Windows shows for a program file, as a PNG data URL (the
/// activity settings list: shown on this computer only)
pub fn file_icon(path: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let ok = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if ok == 0 || info.hIcon.is_null() {
            return None;
        }
        let url = list::icon_url(info.hIcon);
        DestroyIcon(info.hIcon);
        url
    }
}

pub fn start(app: &AppHandle, id: &str, fps: u32) -> Result<Started, String> {
    stop(app, None, true);
    let window = app.get_webview_window(crate::MAIN).ok_or("no window")?;
    let (item, surface) = item_for(id).map_err(|e| format!("source: {e}"))?;
    let (device, context, d3d) = device().map_err(|e| format!("device: {e}"))?;
    let size = item.Size().map_err(|e| e.to_string())?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &d3d,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        size,
    )
    .map_err(|e| format!("pool: {e}"))?;
    let capture = pool
        .CreateCaptureSession(&item)
        .map_err(|e| format!("session: {e}"))?;
    let _ = capture.SetIsCursorCaptureEnabled(true);
    // no yellow frame around what is shared (Windows 11)
    let _ = capture.SetIsBorderRequired(false);

    let session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
    let frames = Arc::new(Mutex::new(Frames {
        session,
        window: window.clone(),
        device,
        context,
        d3d,
        staging: None,
        pool_size: size,
        buffer: None,
        next_slot: 0,
        seq: 0,
        interval: Duration::from_micros(1_000_000 / fps.clamp(1, MAX_FPS) as u64),
        last: None,
    }));

    let handler_frames = frames.clone();
    pool.FrameArrived(
        &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
            let Some(pool) = pool.as_ref() else {
                return Ok(());
            };
            let frame = pool.TryGetNextFrame()?;
            if let Ok(mut f) = handler_frames.lock() {
                let _ = f.take(&frame, pool);
            }
            let _ = frame.Close();
            Ok(())
        }),
    )
    .map_err(|e| e.to_string())?;

    // the shared window was closed: the share ends, as in a browser
    let ended_app = app.clone();
    item.Closed(
        &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
            let app = ended_app.clone();
            std::thread::spawn(move || stop(&app, Some(session), true));
            Ok(())
        }),
    )
    .map_err(|e| e.to_string())?;

    capture.StartCapture().map_err(|e| format!("start: {e}"))?;
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Capture {
        session,
        capture,
        pool,
        frames,
    });
    Ok(Started {
        session,
        width: size.Width,
        height: size.Height,
        surface,
    })
}

/// The page wants fewer or more frames (a quality was chosen)
pub fn set_rate(session: u32, fps: u32) {
    if let Some(c) = CURRENT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if c.session == session {
            if let Ok(mut f) = c.frames.lock() {
                f.interval = Duration::from_micros(1_000_000 / fps.clamp(1, MAX_FPS) as u64);
            }
        }
    }
}

/// Ends the share (`session` None: whichever is running). `tell_page` when
/// the end did not come from the page (the shared window was closed).
pub fn stop(app: &AppHandle, session: Option<u32>, tell_page: bool) {
    let current = {
        let mut lock = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        match lock.as_ref() {
            Some(c) if session.is_none() || session == Some(c.session) => lock.take(),
            _ => None,
        }
    };
    let Some(c) = current else { return };
    let _ = c.capture.Close();
    let _ = c.pool.Close();
    let buffer = c.frames.lock().ok().and_then(|mut f| f.buffer.take());
    if let Some(w) = app.get_webview_window(crate::MAIN) {
        if let Some(b) = buffer {
            close_buffer(&w, b);
        }
        if tell_page {
            let _ = w.eval(format!(
                "window.__zrzurScreen&&window.__zrzurScreen.ended({})",
                c.session
            ));
        }
    }
}
