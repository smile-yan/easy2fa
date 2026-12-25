//! iOS camera backend built on AVFoundation.
//!
//! `AVCaptureVideoDataOutput` delivers BGRA frames on a dedicated serial
//! dispatch queue; a small Objective-C delegate copies each frame and hands it
//! to the Rust worker thread, which publishes previews and decodes QR codes.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput,
    AVCaptureOutput, AVCaptureSession, AVCaptureSessionPreset640x480, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaType, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

use crate::{CameraInfo, ScanStatus, SharedRef, fail, fit_rgb, publish_frame, set_status};

const MAX_EDGE: u32 = 640;
const FRAME_INTERVAL: Duration = Duration::from_millis(60);

struct Frame {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

struct FrameDelegateIvars {
    sender: SyncSender<Frame>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "Easy2faCaptureFrameDelegate"]
    #[ivars = FrameDelegateIvars]
    struct FrameDelegate;

    impl FrameDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(
            &self,
            _output: &AVCaptureOutput,
            sample_buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            if let Some(frame) = frame_from_sample_buffer(sample_buffer) {
                let _ = self.ivars().sender.try_send(frame);
            }
        }
    }

    unsafe impl NSObjectProtocol for FrameDelegate {}
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for FrameDelegate {}
);

impl FrameDelegate {
    fn new(sender: SyncSender<Frame>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(FrameDelegateIvars { sender });
        unsafe { msg_send![super(this), init] }
    }
}

fn video_media_type() -> Result<&'static AVMediaType, String> {
    unsafe { AVMediaTypeVideo }.ok_or_else(|| "Video capture is not available".to_owned())
}

pub(crate) fn list_cameras() -> Vec<CameraInfo> {
    let Ok(media_type) = video_media_type() else {
        return Vec::new();
    };
    let has_device = unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media_type) }.is_some();
    if has_device {
        vec![CameraInfo {
            id: "default".to_owned(),
            label: "Back camera".to_owned(),
        }]
    } else {
        Vec::new()
    }
}

/// Ask iOS for camera access. Safe to call from any thread.
pub fn request_camera_permission() {
    let Ok(media_type) = video_media_type() else {
        return;
    };
    let block = RcBlock::new(|_granted: Bool| {});
    unsafe {
        AVCaptureDevice::requestAccessForMediaType_completionHandler(media_type, &block);
    }
}

fn wait_for_permission(shared: &SharedRef, stop: &Arc<AtomicBool>) -> Result<(), String> {
    let media_type = video_media_type()?;
    let mut requested = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media_type) };
        if status == AVAuthorizationStatus::Authorized {
            return Ok(());
        }
        if status == AVAuthorizationStatus::Denied || status == AVAuthorizationStatus::Restricted {
            return Err(
                "Camera access is turned off. Enable camera access for easy2fa in Settings."
                    .to_owned(),
            );
        }
        set_status(shared, ScanStatus::PermissionNeeded);
        if !requested {
            requested = true;
            request_camera_permission();
        }
        thread::sleep(Duration::from_millis(120));
    }
}

/// Configure the output connection to deliver upright portrait video buffers.
/// Returns `true` when AVFoundation will rotate frames for us.
#[allow(deprecated)]
fn configure_video_orientation(
    output: &AVCaptureVideoDataOutput,
    media_type: &AVMediaType,
) -> bool {
    unsafe {
        let Some(connection) = output.connectionWithMediaType(media_type) else {
            return false;
        };
        if connection.isVideoOrientationSupported() {
            connection
                .setVideoOrientation(objc2_av_foundation::AVCaptureVideoOrientation::Portrait);
            true
        } else {
            false
        }
    }
}

fn apply_video_settings(output: &AVCaptureVideoDataOutput) {
    let key: &NSString = unsafe { kCVPixelBufferPixelFormatTypeKey }.as_ref();
    let value = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA);
    let settings = unsafe {
        NSDictionary::<NSString, NSNumber>::dictionaryWithObject_forKey(
            &value,
            ProtocolObject::from_ref(key),
        )
    };
    let settings: Retained<NSDictionary<NSString, AnyObject>> =
        unsafe { Retained::cast_unchecked(settings) };
    unsafe { output.setVideoSettings(Some(&settings)) };
}

pub(crate) fn run(camera: Option<String>, shared: SharedRef, stop: Arc<AtomicBool>) {
    let _ = camera;
    if let Err(err) = run_inner(&shared, &stop) {
        if !stop.load(Ordering::Relaxed) {
            fail(&shared, err);
        }
    }
}

fn run_inner(shared: &SharedRef, stop: &Arc<AtomicBool>) -> Result<(), String> {
    wait_for_permission(shared, stop)?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }

    let media_type = video_media_type()?;
    let device = unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media_type) }
        .ok_or_else(|| "No camera was found on this device".to_owned())?;

    let session = unsafe { AVCaptureSession::new() };
    unsafe { session.beginConfiguration() };
    unsafe { session.setSessionPreset(AVCaptureSessionPreset640x480) };

    let input = unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(&device) }
        .map_err(|err| format!("Could not open the camera: {}", err.localizedDescription()))?;
    if !unsafe { session.canAddInput(&input) } {
        return Err("The camera input could not be added".into());
    }
    unsafe { session.addInput(&input) };

    let output = unsafe { AVCaptureVideoDataOutput::new() };
    unsafe { output.setAlwaysDiscardsLateVideoFrames(true) };
    apply_video_settings(&output);
    if !unsafe { session.canAddOutput(&output) } {
        return Err("The camera output could not be added".into());
    }
    unsafe { session.addOutput(&output) };

    let rotated_by_avf = configure_video_orientation(&output, media_type);

    let (sender, receiver): (SyncSender<Frame>, Receiver<Frame>) = mpsc::sync_channel(2);
    let delegate = FrameDelegate::new(sender);
    let queue = DispatchQueue::new("com.easy2fa.scan.frames", None);
    unsafe {
        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*delegate)),
            Some(&queue),
        );
    }

    unsafe { session.commitConfiguration() };
    unsafe { session.startRunning() };
    set_status(shared, ScanStatus::Scanning);

    let started = Instant::now();
    let mut received_frame = false;
    let mut last_publish = Instant::now() - FRAME_INTERVAL;
    while !stop.load(Ordering::Relaxed) {
        match receiver.recv_timeout(Duration::from_millis(80)) {
            Ok(frame) => {
                received_frame = true;
                if last_publish.elapsed() < FRAME_INTERVAL {
                    continue;
                }
                last_publish = Instant::now();
                let (width, height, rgb) = if rotated_by_avf {
                    (frame.width as u32, frame.height as u32, frame.rgb)
                } else {
                    crate::rotate_rgb(frame.rgb, frame.width, frame.height, 90, false)
                };
                let (width, height, rgb) = fit_rgb(rgb, width, height, MAX_EDGE);
                publish_frame(shared, width, height, rgb);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !received_frame && started.elapsed() > Duration::from_secs(8) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    unsafe { output.setSampleBufferDelegate_queue(None, None) };
    unsafe { session.stopRunning() };
    drop(output);
    drop(input);
    drop(device);
    drop(queue);
    drop(delegate);
    drop(session);

    if !received_frame && !stop.load(Ordering::Relaxed) {
        return Err(
            "The camera did not deliver any video frames. Check camera access and whether \
             another app is using the camera."
                .into(),
        );
    }
    Ok(())
}

fn frame_from_sample_buffer(sample: &CMSampleBuffer) -> Option<Frame> {
    let image_buffer = unsafe { sample.image_buffer() }?;
    let pixel_buffer: &CVPixelBuffer = &image_buffer;
    if CVPixelBufferGetPixelFormatType(pixel_buffer) != kCVPixelFormatType_32BGRA {
        return None;
    }
    let lock_flags = CVPixelBufferLockFlags::ReadOnly;
    if unsafe { CVPixelBufferLockBaseAddress(pixel_buffer, lock_flags) } != 0 {
        return None;
    }
    let width = CVPixelBufferGetWidth(pixel_buffer);
    let height = CVPixelBufferGetHeight(pixel_buffer);
    let bytes_per_row = CVPixelBufferGetBytesPerRow(pixel_buffer);
    let base = CVPixelBufferGetBaseAddress(pixel_buffer).cast::<u8>();
    if base.is_null() || width == 0 || height == 0 || bytes_per_row < width * 4 {
        unsafe { CVPixelBufferUnlockBaseAddress(pixel_buffer, lock_flags) };
        return None;
    }
    let mut rgb = vec![0u8; width * height * 3];
    for y in 0..height {
        let row = unsafe { std::slice::from_raw_parts(base.add(y * bytes_per_row), width * 4) };
        let dst_row = y * width * 3;
        for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
            let dst = dst_row + x * 3;
            rgb[dst] = px[2];
            rgb[dst + 1] = px[1];
            rgb[dst + 2] = px[0];
        }
    }
    unsafe { CVPixelBufferUnlockBaseAddress(pixel_buffer, lock_flags) };
    Some(Frame { width, height, rgb })
}
