//! Desktop camera backend powered by `nokhwa` (AVFoundation / MSMF / V4L2).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType};
use nokhwa::{Buffer, Camera, native_api_backend, query};

use crate::{CameraInfo, ScanStatus, SharedRef, fail, fit_rgb, publish_frame, set_status};

/// Longest edge for previews and QR decoding. Keeps frames small enough for
/// smooth JPEG IPC to the WebView while QR modules stay clearly visible.
const MAX_EDGE: u32 = 640;

/// Minimum interval between processed frames (~18 fps).
const FRAME_INTERVAL: Duration = Duration::from_millis(55);

fn native_cameras() -> Vec<(CameraInfo, CameraIndex)> {
    let Some(backend) = native_api_backend() else {
        return Vec::new();
    };
    let Ok(devices) = query(backend) else {
        return Vec::new();
    };
    devices
        .into_iter()
        .enumerate()
        .map(|(position, device)| {
            let index = device.index().clone();
            let id = index.as_string();
            let name = device.human_name();
            let label = if name.trim().is_empty() {
                format!("Camera {}", position + 1)
            } else {
                name
            };
            (CameraInfo { id, label }, index)
        })
        .collect()
}

pub(crate) fn list_cameras() -> Vec<CameraInfo> {
    native_cameras().into_iter().map(|(info, _)| info).collect()
}

fn resolve_camera(requested: Option<String>) -> Result<CameraIndex, String> {
    let cameras = native_cameras();
    if let Some(id) = requested {
        if let Some((_, index)) = cameras.iter().find(|(info, _)| info.id == id) {
            return Ok(index.clone());
        }
        if let Ok(position) = id.parse::<u32>() {
            return Ok(CameraIndex::Index(position));
        }
        return Err(format!("Camera \"{id}\" was not found"));
    }
    cameras
        .into_iter()
        .next()
        .map(|(_, index)| index)
        .ok_or_else(|| "No camera was found on this computer".to_owned())
}

/// Ask the OS for camera access before opening the device.
///
/// macOS requires an explicit AVFoundation authorization request; without it
/// the capture session can start without ever delivering frames. Windows and
/// Linux grant camera access through the OS privacy settings directly.
#[cfg(target_os = "macos")]
fn wait_for_permission(shared: &SharedRef, stop: &AtomicBool) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    nokhwa::nokhwa_initialize(move |granted| {
        let _ = tx.send(granted);
    });
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(true) => return Ok(()),
            Ok(false) => {
                return Err(
                    "Camera access is denied. Allow camera access for easy2fa in System Settings \
                     → Privacy & Security → Camera."
                        .into(),
                );
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                set_status(shared, ScanStatus::PermissionNeeded);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Camera permission request failed".into());
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn wait_for_permission(_shared: &SharedRef, _stop: &AtomicBool) -> Result<(), String> {
    Ok(())
}

/// Decode one camera frame to RGB. MJPEG frames are decoded with the `image`
/// crate so the build does not need nokhwa's mozjpeg C dependency.
fn decode_frame(buffer: &Buffer) -> Result<(u32, u32, Vec<u8>), String> {
    if buffer.source_frame_format() == FrameFormat::MJPEG {
        let image = image::load_from_memory_with_format(buffer.buffer(), image::ImageFormat::Jpeg)
            .map_err(|err| format!("Could not decode MJPEG camera frame: {err}"))?;
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        Ok((width, height, rgb.into_raw()))
    } else {
        let image = buffer
            .decode_image::<RgbFormat>()
            .map_err(|err| format!("Could not decode camera frame: {err}"))?;
        let (width, height) = image.dimensions();
        Ok((width, height, image.into_raw()))
    }
}

pub(crate) fn run(camera: Option<String>, shared: SharedRef, stop: Arc<AtomicBool>) {
    let index = match resolve_camera(camera) {
        Ok(index) => index,
        Err(err) => {
            fail(&shared, err);
            return;
        }
    };

    if let Err(err) = wait_for_permission(&shared, &stop) {
        if !stop.load(Ordering::Relaxed) {
            fail(&shared, err);
        }
        return;
    }
    if stop.load(Ordering::Relaxed) {
        return;
    }

    let requested =
        RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestFrameRate);
    let mut camera = match Camera::new(index, requested) {
        Ok(camera) => camera,
        Err(err) => {
            fail(
                &shared,
                format!("Could not open camera (check camera permissions): {err}"),
            );
            return;
        }
    };
    if let Err(err) = camera.open_stream() {
        fail(&shared, format!("Could not start camera stream: {err}"));
        return;
    }

    set_status(&shared, ScanStatus::Scanning);
    let mut last_frame = Instant::now() - FRAME_INTERVAL;
    while !stop.load(Ordering::Relaxed) {
        match camera.frame() {
            Ok(buffer) => match decode_frame(&buffer) {
                Ok((width, height, rgb)) => {
                    let (width, height, rgb) = fit_rgb(rgb, width, height, MAX_EDGE);
                    publish_frame(&shared, width, height, rgb);
                }
                Err(err) => {
                    fail(&shared, err);
                    break;
                }
            },
            Err(err) => {
                fail(&shared, format!("Camera capture failed: {err}"));
                break;
            }
        }

        if let Some(wait) = FRAME_INTERVAL.checked_sub(last_frame.elapsed()) {
            thread::sleep(wait);
        }
        last_frame = Instant::now();
    }

    let _ = camera.stop_stream();
}
