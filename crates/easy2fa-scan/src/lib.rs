//! Camera-powered QR scanning for every easy2fa shell.
//!
//! One [`Scanner`] API wraps the platform camera backend:
//!
//! - desktop (macOS / Windows / Linux): `nokhwa`
//! - Android: Camera2 NDK + `AImageReader`
//! - iOS: AVFoundation video data output
//!
//! Captured frames are converted to RGB, decoded in Rust with `rqrr`, and the
//! latest preview frame plus every decoded payload is exposed through a
//! lock-protected snapshot. Secrets only ever travel through the decoded
//! `otpauth://` / `steam://` text and are never logged.

mod decode;

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod desktop;
#[cfg(target_os = "ios")]
mod ios;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use decode::{decode_grayscale, decode_rgb, rgb_to_gray};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use decode::{decode_image_bytes, encode_preview_jpeg};

/// A camera device that can be opened for scanning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// Opaque backend identifier passed back to [`Scanner::start`].
    pub id: String,
    /// Human readable label for camera pickers.
    pub label: String,
}

/// Lifecycle state of a running scan session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanStatus {
    /// The backend is still opening the camera.
    Starting,
    /// Waiting for the user to grant camera permission.
    PermissionNeeded,
    /// Frames are being delivered and decoded.
    Scanning,
    /// The session could not continue.
    Failed(String),
}

/// A point-in-time view of a scan session.
#[derive(Debug, Clone)]
pub struct ScanSnapshot {
    pub status: ScanStatus,
    /// Monotonically increasing frame counter. Increases once per capture.
    pub frame_seq: u64,
    pub width: u32,
    pub height: u32,
    /// RGB888 preview for `frame_seq`. Empty when the caller already has this
    /// frame (see [`Scanner::snapshot_after`]).
    pub rgb: Vec<u8>,
    /// Distinct QR payloads decoded so far, in first-seen order.
    pub decoded: Vec<String>,
}

pub(crate) struct Shared {
    pub(crate) status: ScanStatus,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgb: Vec<u8>,
    pub(crate) frame_seq: u64,
    pub(crate) decoded: Vec<String>,
}

pub(crate) type SharedRef = Arc<Mutex<Shared>>;

pub(crate) fn lock_shared(shared: &SharedRef) -> MutexGuard<'_, Shared> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn new_shared() -> SharedRef {
    Arc::new(Mutex::new(Shared {
        status: ScanStatus::Starting,
        width: 0,
        height: 0,
        rgb: Vec::new(),
        frame_seq: 0,
        decoded: Vec::new(),
    }))
}

pub(crate) fn set_status(shared: &SharedRef, status: ScanStatus) {
    lock_shared(shared).status = status;
}

pub(crate) fn fail(shared: &SharedRef, message: impl Into<String>) {
    set_status(shared, ScanStatus::Failed(message.into()));
}

/// Store a decoded RGB frame as the latest preview and harvest QR codes from it.
pub(crate) fn publish_frame(shared: &SharedRef, width: u32, height: u32, rgb: Vec<u8>) {
    let payloads = decode_rgb(&rgb, width, height);
    let mut state = lock_shared(shared);
    state.status = ScanStatus::Scanning;
    state.width = width;
    state.height = height;
    state.rgb = rgb;
    state.frame_seq = state.frame_seq.wrapping_add(1);
    for payload in payloads {
        if !state.decoded.contains(&payload) && state.decoded.len() < 64 {
            state.decoded.push(payload);
        }
    }
}

/// Resize an RGB buffer so its longest edge is at most `max_edge`, keeping the
/// aspect ratio. Returns the buffer unchanged when it already fits.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux",
    target_os = "android",
    target_os = "ios"
))]
pub(crate) fn fit_rgb(rgb: Vec<u8>, width: u32, height: u32, max_edge: u32) -> (u32, u32, Vec<u8>) {
    if width <= max_edge && height <= max_edge {
        return (width, height, rgb);
    }
    let scale = f64::from(max_edge) / f64::from(width.max(height));
    let nw = ((f64::from(width) * scale).round() as u32).max(1);
    let nh = ((f64::from(height) * scale).round() as u32).max(1);
    let mut out = vec![0u8; nw as usize * nh as usize * 3];
    for y in 0..nh {
        let sy = ((u64::from(y) * u64::from(height)) / u64::from(nh)) as usize;
        for x in 0..nw {
            let sx = ((u64::from(x) * u64::from(width)) / u64::from(nw)) as usize;
            let src = (sy * width as usize + sx) * 3;
            let dst = (y as usize * nw as usize + x as usize) * 3;
            if src + 2 < rgb.len() && dst + 2 < out.len() {
                out[dst..dst + 3].copy_from_slice(&rgb[src..src + 3]);
            }
        }
    }
    (nw, nh, out)
}

/// Rotate an RGB888 buffer clockwise by `degrees` (0/90/180/270) and
/// optionally mirror it horizontally (front-facing camera preview).
#[allow(dead_code)]
pub(crate) fn rotate_rgb(
    rgb: Vec<u8>,
    width: usize,
    height: usize,
    degrees: u32,
    mirror: bool,
) -> (u32, u32, Vec<u8>) {
    let degrees = degrees % 360;
    if degrees == 0 && !mirror {
        return (width as u32, height as u32, rgb);
    }
    let (dst_w, dst_h) = match degrees {
        90 | 270 => (height, width),
        _ => (width, height),
    };
    let mut out = vec![0u8; dst_w * dst_h * 3];
    for y in 0..height {
        for x in 0..width {
            let (mut dx, dy) = match degrees {
                90 => (height - 1 - y, x),
                180 => (width - 1 - x, height - 1 - y),
                270 => (y, width - 1 - x),
                _ => (x, y),
            };
            if mirror {
                dx = dst_w - 1 - dx;
            }
            let src = (y * width + x) * 3;
            let dst = (dy * dst_w + dx) * 3;
            out[dst..dst + 3].copy_from_slice(&rgb[src..src + 3]);
        }
    }
    (dst_w as u32, dst_h as u32, out)
}

/// Platform camera backend entry point.
pub(crate) fn backend_list_cameras() -> Vec<CameraInfo> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        desktop::list_cameras()
    }
    #[cfg(target_os = "android")]
    {
        android::list_cameras()
    }
    #[cfg(target_os = "ios")]
    {
        ios::list_cameras()
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        Vec::new()
    }
}

/// Run the platform capture loop until `stop` is set.
pub(crate) fn backend_run(camera: Option<String>, shared: SharedRef, stop: Arc<AtomicBool>) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    desktop::run(camera, shared, stop);

    #[cfg(target_os = "android")]
    android::run(camera, shared, stop);

    #[cfg(target_os = "ios")]
    ios::run(camera, shared, stop);

    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        let _ = (camera, stop);
        fail(&shared, "Camera scanning is not supported on this platform");
    }
}

/// A live camera scan session.
///
/// Dropping the scanner stops the capture thread. Call [`Scanner::stop`] to
/// wait briefly for the camera to be released before starting another scan.
pub struct Scanner {
    shared: SharedRef,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Scanner {
    /// Cameras that can currently be opened.
    pub fn list_cameras() -> Vec<CameraInfo> {
        backend_list_cameras()
    }

    /// Start scanning with the camera identified by `camera` (or the backend's
    /// default camera when `None`).
    pub fn start(camera: Option<String>) -> Result<Self, String> {
        let shared = new_shared();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_shared = Arc::clone(&shared);
        let thread_stop = Arc::clone(&stop);
        let join = thread::Builder::new()
            .name("easy2fa-scan".into())
            .spawn(move || backend_run(camera, thread_shared, thread_stop))
            .map_err(|err| format!("Failed to start camera thread: {err}"))?;
        Ok(Self {
            shared,
            stop,
            join: Some(join),
        })
    }

    /// Snapshot the session; the preview frame is included only when
    /// `since_frame` is behind the current frame counter.
    pub fn snapshot_after(&self, since_frame: u64) -> ScanSnapshot {
        let state = lock_shared(&self.shared);
        let rgb = if state.frame_seq != since_frame {
            state.rgb.clone()
        } else {
            Vec::new()
        };
        ScanSnapshot {
            status: state.status.clone(),
            frame_seq: state.frame_seq,
            width: state.width,
            height: state.height,
            rgb,
            decoded: state.decoded.clone(),
        }
    }

    /// Snapshot the session including the latest preview frame.
    pub fn snapshot(&self) -> ScanSnapshot {
        self.snapshot_after(0)
    }

    /// Signal the capture thread to stop and wait briefly for it to wind down.
    pub fn stop(&mut self) {
        self.signal_stop();
    }

    fn signal_stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join.take() {
            let deadline = Instant::now() + Duration::from_millis(500);
            while !handle.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for Scanner {
    fn drop(&mut self) {
        self.signal_stop();
    }
}

#[cfg(target_os = "android")]
pub use android::{request_camera_permission, set_android_context};
#[cfg(target_os = "ios")]
pub use ios::request_camera_permission;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_rgb_downsizes_proportionally() {
        let rgb = vec![255u8; 8 * 4 * 3];
        let (w, h, out) = fit_rgb(rgb, 8, 4, 4);
        assert_eq!((w, h), (4, 2));
        assert_eq!(out.len(), 4 * 2 * 3);
        let (w, h, same) = fit_rgb(vec![1u8; 2 * 2 * 3], 4, 4, 640);
        assert_eq!((w, h), (4, 4));
        assert_eq!(same.len(), 2 * 2 * 3);
    }

    #[test]
    fn rotate_rgb_rotates_and_mirrors() {
        // 2x1 image: red, green.
        let src = vec![255, 0, 0, 0, 255, 0];
        let (w, h, out) = rotate_rgb(src.clone(), 2, 1, 90, false);
        assert_eq!((w, h), (1, 2));
        assert_eq!(out, vec![255, 0, 0, 0, 255, 0]);
        let (w, h, out) = rotate_rgb(src.clone(), 2, 1, 0, true);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, vec![0, 255, 0, 255, 0, 0]);
        let (w, h, out) = rotate_rgb(src, 2, 1, 270, false);
        assert_eq!((w, h), (1, 2));
        assert_eq!(out, vec![0, 255, 0, 255, 0, 0]);
    }

    #[test]
    fn snapshot_reports_status_and_respects_frame_seq() {
        let shared = new_shared();
        set_status(&shared, ScanStatus::PermissionNeeded);
        publish_frame(&shared, 2, 1, vec![10, 20, 30, 40, 50, 60]);
        let scanner = Scanner {
            shared: Arc::clone(&shared),
            stop: Arc::new(AtomicBool::new(false)),
            join: None,
        };
        let snap = scanner.snapshot_after(0);
        assert_eq!(snap.status, ScanStatus::Scanning);
        assert_eq!(snap.frame_seq, 1);
        assert_eq!(snap.rgb.len(), 6);
        assert!(scanner.snapshot_after(1).rgb.is_empty());
        assert!(scanner.snapshot_after(1).decoded.is_empty());
    }
}
