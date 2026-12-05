//! Windows: the computer's sound for a screen share, as Electron's
//! "loopback" gives it, but without this app's own sound. Everything the
//! app's process tree plays (the call's voices, the web view runs as its
//! child) is left out, so the people in the call never hear themselves
//! back. WASAPI process loopback (Windows 10 2004 and later).
//!
//! The sound goes to the page the way the screen's frames do: memory both
//! share, in slots of 20 ms, and a short message for each. The page turns
//! it into an audio track.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindow};
use windows::core::{implement, w, IUnknown, Interface, Ref, HRESULT};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, BLOB, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Environment12, ICoreWebView2SharedBuffer, ICoreWebView2_17, ICoreWebView2_2,
    COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_ONLY,
};

pub const RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
/// 20 ms a slot
const FRAMES: usize = 960;
const SLOT_BYTES: usize = FRAMES * CHANNELS as usize * 4;
const SLOTS: usize = 12;
const HEADER: usize = 64;

// (implement makes the object agile itself, as the activation needs)
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// An audio client recording everything but this app's process tree
fn client() -> windows::core::Result<IAudioClient> {
    client_for(
        unsafe { GetCurrentProcessId() },
        PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    )
}

/// The web view's browser process. Its sound (the call's voices) must be
/// left out, and Windows does not count it as part of this app's process
/// tree (measured 2026-12-05: excluding our own tree still recorded the
/// page's sound in full; excluding this process's tree removed it).
fn browser_process(window: &WebviewWindow) -> Option<u32> {
    let (tx, rx) = mpsc::channel();
    window
        .with_webview(move |wv| unsafe {
            let mut pid = 0u32;
            let ok = wv
                .controller()
                .CoreWebView2()
                .and_then(|core| core.BrowserProcessId(&mut pid))
                .is_ok();
            let _ = tx.send(ok.then_some(pid).filter(|p| *p != 0));
        })
        .ok()?;
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .ok()
        .flatten()
}

fn client_for(pid: u32, mode: PROCESS_LOOPBACK_MODE) -> windows::core::Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: mode,
            },
        },
    };
    // never cleared: clearing would free `params` (on the stack) as a heap blob
    let pv = std::mem::ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: &mut params as *mut _ as *mut u8,
                    },
                },
            }),
        },
    });
    let (tx, rx) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
    let op = unsafe {
        ActivateAudioInterfaceAsync(
            w!("VAD\\Process_Loopback"),
            &IAudioClient::IID,
            Some(&*pv),
            &handler,
        )?
    };
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    let mut hr = HRESULT(0);
    let mut unknown: Option<IUnknown> = None;
    unsafe { op.GetActivateResult(&mut hr, &mut unknown)? };
    hr.ok()?;
    unknown
        .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?
        .cast()
}
struct Shared(ICoreWebView2SharedBuffer);
// SAFETY: made, posted and closed on the web view's thread (with_webview);
// the capture thread only writes into its memory
unsafe impl Send for Shared {}
impl Shared {
    fn close(&self) {
        unsafe {
            let _ = self.0.Close();
        }
    }
}

struct Running {
    session: u32,
    stop: Arc<AtomicBool>,
}

static CURRENT: Mutex<Option<Running>> = Mutex::new(None);
static NEXT: AtomicU32 = AtomicU32::new(1);

fn new_buffer(window: &WebviewWindow, session: u32) -> Option<(Shared, usize)> {
    let (tx, rx) = mpsc::channel();
    window
        .with_webview(move |wv| {
            let made = (|| unsafe {
                let core = wv.controller().CoreWebView2().ok()?;
                let core2: ICoreWebView2_2 = core.cast().ok()?;
                let env: ICoreWebView2Environment12 = core2.Environment().ok()?.cast().ok()?;
                let buffer = env
                    .CreateSharedBuffer((HEADER + SLOTS * SLOT_BYTES) as u64)
                    .ok()?;
                let mut ptr: *mut u8 = std::ptr::null_mut();
                buffer.Buffer(&mut ptr).ok()?;
                if ptr.is_null() {
                    return None;
                }
                std::ptr::write_bytes(ptr, 0, HEADER);
                let info = serde_json::json!({
                    "zrzurSound": session,
                    "slots": SLOTS,
                    "slotBytes": SLOT_BYTES,
                    "header": HEADER,
                    "sampleRate": RATE,
                    "channels": CHANNELS,
                })
                .to_string();
                let core17: ICoreWebView2_17 = core.cast().ok()?;
                core17
                    .PostSharedBufferToScript(
                        &buffer,
                        COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_ONLY,
                        &windows_core::HSTRING::from(info),
                    )
                    .ok()?;
                Some((Shared(buffer), ptr as usize))
            })();
            let _ = tx.send(made);
        })
        .ok()?;
    rx.recv_timeout(Duration::from_secs(5)).ok().flatten()
}

/// Starts recording the computer's sound for the page; the session number
/// the page's messages carry
pub fn start(app: &AppHandle) -> Result<u32, String> {
    stop(None);
    let window = app.get_webview_window(crate::MAIN).ok_or("no window")?;
    let session = NEXT.fetch_add(1, Ordering::Relaxed);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let flag = stop_flag.clone();
    std::thread::Builder::new()
        .name("zrzur-sound".into())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let result = record(&window, session, &flag, &ready_tx);
            if let Err(e) = result {
                let _ = ready_tx.send(Err(e.to_string()));
            }
            unsafe { CoUninitialize() };
        })
        .map_err(|e| e.to_string())?;
    match ready_rx.recv_timeout(Duration::from_secs(6)) {
        Ok(Ok(())) => {
            *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running {
                session,
                stop: stop_flag,
            });
            Ok(session)
        }
        Ok(Err(e)) => Err(e),
        Err(_) => {
            stop_flag.store(true, Ordering::Relaxed);
            Err("timeout".into())
        }
    }
}

fn record(
    window: &WebviewWindow,
    session: u32,
    stop: &AtomicBool,
    ready: &mpsc::Sender<Result<(), String>>,
) -> windows::core::Result<()> {
    let client = match browser_process(window) {
        Some(pid) => client_for(pid, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE)?,
        None => client()?,
    };
    let format = WAVEFORMATEX {
        wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
        nChannels: CHANNELS as u16,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * CHANNELS * 4,
        nBlockAlign: (CHANNELS * 4) as u16,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            200_000,
            0,
            &format,
            None,
        )?;
    }
    let event = unsafe { CreateEventW(None, false, false, None)? };
    unsafe { client.SetEventHandle(event)? };
    let capture: IAudioCaptureClient = unsafe { client.GetService()? };
    let Some((buffer, ptr)) = new_buffer(window, session) else {
        unsafe {
            let _ = CloseHandle(event);
        }
        return Err(windows::Win32::Foundation::E_FAIL.into());
    };
    unsafe { client.Start()? };
    let _ = ready.send(Ok(()));

    let mut pending: Vec<f32> = Vec::with_capacity(FRAMES * CHANNELS as usize * 2);
    let mut slot = 0usize;
    let mut seq: u32 = 0;
    let base = ptr as *mut u8;
    while !stop.load(Ordering::Relaxed) {
        if unsafe { WaitForSingleObject(event, 100) } != WAIT_OBJECT_0 {
            continue;
        }
        loop {
            let size = unsafe { capture.GetNextPacketSize()? };
            if size == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)? };
            let n = frames as usize * CHANNELS as usize;
            if flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null() {
                pending.extend(std::iter::repeat_n(0.0, n));
            } else {
                pending.extend_from_slice(unsafe {
                    std::slice::from_raw_parts(data as *const f32, n)
                });
            }
            unsafe { capture.ReleaseBuffer(frames)? };
        }
        let chunk = FRAMES * CHANNELS as usize;
        while pending.len() >= chunk {
            seq = seq.wrapping_add(1).max(1);
            unsafe {
                let mark = base.add(slot * 4) as *mut u32;
                mark.write_volatile(0);
                std::ptr::copy_nonoverlapping(
                    pending.as_ptr() as *const u8,
                    base.add(HEADER + slot * SLOT_BYTES),
                    SLOT_BYTES,
                );
                std::sync::atomic::fence(Ordering::Release);
                mark.write_volatile(seq);
            }
            pending.drain(..chunk);
            let message = serde_json::json!({
                "zrzurSoundFrame": session,
                "slot": slot,
                "seq": seq,
                "frames": FRAMES,
            })
            .to_string();
            let _ = window.with_webview(move |wv| unsafe {
                if let Ok(core) = wv.controller().CoreWebView2() {
                    let _ = core.PostWebMessageAsJson(&windows_core::HSTRING::from(message));
                }
            });
            slot = (slot + 1) % SLOTS;
        }
    }
    unsafe {
        let _ = client.Stop();
        let _ = CloseHandle(event);
    }
    let _ = window.with_webview(move |_| buffer.close());
    Ok(())
}

/// Ends the recording (`session` None: whichever runs)
pub fn stop(session: Option<u32>) {
    let mut lock = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = lock.as_ref() {
        if session.is_none() || session == Some(r.session) {
            r.stop.store(true, Ordering::Relaxed);
            *lock = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand: cargo test -- --ignored loopback_records (plays nothing itself)
    #[test]
    #[ignore]
    fn loopback_records() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let client = client().expect("client");
        let format = WAVEFORMATEX {
            wFormatTag: 3,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        unsafe {
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                        | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    200_000,
                    0,
                    &format,
                    None,
                )
                .expect("init");
            let event = CreateEventW(None, false, false, None).unwrap();
            client.SetEventHandle(event).unwrap();
            let capture: IAudioCaptureClient = client.GetService().unwrap();
            client.Start().unwrap();
            let mut total = 0u32;
            for _ in 0..50 {
                WaitForSingleObject(event, 100);
                while capture.GetNextPacketSize().unwrap() > 0 {
                    let mut data: *mut u8 = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .unwrap();
                    total += frames;
                    capture.ReleaseBuffer(frames).unwrap();
                }
            }
            client.Stop().unwrap();
            println!("frames in 5 s: {total}");
        }
    }

    /// Loudness recorded for `ms` while `play` runs. By hand:
    /// cargo test -- --ignored --nocapture loopback_tree
    fn loudness_while(ms: u32, play: impl FnOnce() -> std::process::Child) -> f64 {
        loudness_of(client, ms, play)
    }

    fn loudness_of(
        make: impl FnOnce() -> windows::core::Result<IAudioClient>,
        ms: u32,
        play: impl FnOnce() -> std::process::Child,
    ) -> f64 {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let client = make().expect("client");
        let format = WAVEFORMATEX {
            wFormatTag: 3,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let mut child = play();
        let (mut sum, mut n) = (0f64, 0usize);
        unsafe {
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                        | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                    200_000,
                    0,
                    &format,
                    None,
                )
                .expect("init");
            let event = CreateEventW(None, false, false, None).unwrap();
            client.SetEventHandle(event).unwrap();
            let capture: IAudioCaptureClient = client.GetService().unwrap();
            client.Start().unwrap();
            let end = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
            while std::time::Instant::now() < end {
                WaitForSingleObject(event, 100);
                while capture.GetNextPacketSize().unwrap() > 0 {
                    let mut data: *mut u8 = std::ptr::null_mut();
                    let (mut frames, mut flags) = (0u32, 0u32);
                    capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .unwrap();
                    let s = std::slice::from_raw_parts(data as *const f32, frames as usize * 2);
                    for v in s {
                        sum += (*v as f64) * (*v as f64);
                    }
                    n += s.len();
                    capture.ReleaseBuffer(frames).unwrap();
                }
            }
            client.Stop().unwrap();
        }
        let _ = child.kill();
        let _ = child.wait();
        (sum / n.max(1) as f64).sqrt()
    }

    /// A child process of this one playing a sound
    fn alarm() -> std::process::Child {
        let script = "$p=New-Object System.Media.SoundPlayer 'C:\\Windows\\Media\\Alarm01.wav'; $p.PlayLooping(); Start-Sleep 6";
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .spawn()
            .unwrap()
    }

    /// ZRZUR_PID=<pid> ZRZUR_MODE=include|exclude: loudness of 4 s
    #[test]
    #[ignore]
    fn loopback_target() {
        let pid: u32 = std::env::var("ZRZUR_PID").unwrap().parse().unwrap();
        let mode = if std::env::var("ZRZUR_MODE").as_deref() == Ok("include") {
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
        } else {
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
        };
        let rms = loudness_of(
            || client_for(pid, mode),
            4000,
            || {
                std::process::Command::new("cmd")
                    .args(["/c", "rem"])
                    .spawn()
                    .unwrap()
            },
        );
        println!("pid {pid} {mode:?}: rms {rms:.4}");
    }

    #[test]
    #[ignore]
    fn loopback_tree() {
        let own = loudness_while(3000, alarm);
        std::thread::sleep(std::time::Duration::from_secs(4));
        println!("child of this process: rms {own:.4}");
        // the person running the test plays a sound outside now
        let outside = loudness_while(3000, || {
            std::process::Command::new("cmd")
                .args(["/c", "rem"])
                .spawn()
                .unwrap()
        });
        println!("another program: rms {outside:.4}");
    }
}
