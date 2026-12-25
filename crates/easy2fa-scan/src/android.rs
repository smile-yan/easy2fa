//! Android camera backend using the Camera2 NDK and `AImageReader`.
//!
//! Frames arrive as YUV_420_888 through an `ImageReader`, are converted to
//! RGB, rotated into the display orientation and published to the shared scan
//! state. Camera permission is checked with JNI; the UI schedules the runtime
//! permission prompt on the Java main thread via [`request_camera_permission`].

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use jni::objects::{JObject, JObjectArray, JString, JValue};
use jni::{JavaVM, jni_sig, jni_str};
use ndk::looper::ThreadLooper;
use ndk::media::image_reader::{AcquireResult, ImageFormat, ImageReader};
use ndk_sys::{
    ACameraCaptureSession, ACameraCaptureSession_stateCallbacks, ACameraDevice,
    ACameraDevice_StateCallbacks, ACameraIdList, ACameraManager, ACameraMetadata,
    ACameraMetadata_const_entry, ACameraOutputTarget, ACameraWindowType, ACaptureRequest,
    ACaptureSessionOutput, ACaptureSessionOutputContainer, acamera_metadata_tag, camera_status_t,
};

use crate::{CameraInfo, ScanStatus, SharedRef, fail, publish_frame, rotate_rgb, set_status};

/// Capture resolution requested from the camera. 640x480 YUV frames keep CPU
/// usage low while leaving plenty of pixels for QR module detection.
const CAPTURE_WIDTH: i32 = 640;
const CAPTURE_HEIGHT: i32 = 480;
const MAX_IMAGES: i32 = 4;
const PERMISSION_REQUEST_CODE: i32 = 0x2FA;

const PERMISSION_GRANTED: i32 = 0;
const CAMERA_FACING_BACK: i32 = 1;

/// At most one processed frame every ~60 ms (~16 fps).
const FRAME_INTERVAL: Duration = Duration::from_millis(60);

static VM_PTR: AtomicUsize = AtomicUsize::new(0);
static ACTIVITY_PTR: AtomicUsize = AtomicUsize::new(0);

/// Remember the JavaVM and Activity pointers from `android_main` so permission
/// checks and requests can use them later from other threads.
pub fn set_android_context(vm: *mut c_void, activity: *mut c_void) {
    VM_PTR.store(vm as usize, Ordering::Release);
    ACTIVITY_PTR.store(activity as usize, Ordering::Release);
}

fn android_pointers() -> Option<(*mut jni::sys::JavaVM, jni::sys::jobject)> {
    let vm = VM_PTR.load(Ordering::Acquire) as *mut jni::sys::JavaVM;
    let activity = ACTIVITY_PTR.load(Ordering::Acquire) as jni::sys::jobject;
    if vm.is_null() || activity.is_null() {
        None
    } else {
        Some((vm, activity))
    }
}

fn camera_permission_granted() -> Result<bool, String> {
    let (vm_ptr, activity_ptr) =
        android_pointers().ok_or_else(|| "Android activity is not ready".to_owned())?;
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    vm.attach_current_thread(|env| -> jni::errors::Result<bool> {
        let permission = env.new_string("android.permission.CAMERA")?;
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity_ptr)? };
        let value = env.call_method(
            activity,
            jni_str!("checkSelfPermission"),
            jni_sig!("(Ljava/lang/String;)I"),
            &[JValue::Object(&permission)],
        )?;
        Ok(value.i()? == PERMISSION_GRANTED)
    })
    .map_err(|err| format!("Could not check camera permission: {err}"))
}

/// Show the system camera-permission prompt. Must be called on the Java main
/// thread (for example through `AndroidApp::run_on_java_main_thread`).
pub fn request_camera_permission() {
    let Some((vm_ptr, activity_ptr)) = android_pointers() else {
        return;
    };
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    let _ = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let permission = env.new_string("android.permission.CAMERA")?;
        let permissions = JObjectArray::<JString>::new(env, 1, &permission)?;
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity_ptr)? };
        env.call_method(
            activity,
            jni_str!("requestPermissions"),
            jni_sig!("([Ljava/lang/String;I)V"),
            &[
                JValue::from(&permissions),
                JValue::Int(PERMISSION_REQUEST_CODE),
            ],
        )?;
        Ok(())
    });
}

#[link(name = "camera2ndk")]
unsafe extern "C" {
    fn ACameraManager_create() -> *mut ACameraManager;
    fn ACameraManager_delete(manager: *mut ACameraManager);
    fn ACameraManager_getCameraIdList(
        manager: *mut ACameraManager,
        cameraIdList: *mut *mut ACameraIdList,
    ) -> camera_status_t;
    fn ACameraManager_deleteCameraIdList(cameraIdList: *mut ACameraIdList);
    fn ACameraManager_getCameraCharacteristics(
        manager: *mut ACameraManager,
        cameraId: *const c_char,
        characteristics: *mut *mut ACameraMetadata,
    ) -> camera_status_t;
    fn ACameraManager_openCamera(
        manager: *mut ACameraManager,
        cameraId: *const c_char,
        callback: *mut ACameraDevice_StateCallbacks,
        device: *mut *mut ACameraDevice,
    ) -> camera_status_t;
    fn ACameraMetadata_getConstEntry(
        metadata: *const ACameraMetadata,
        tag: u32,
        entry: *mut ACameraMetadata_const_entry,
    ) -> camera_status_t;
    fn ACameraMetadata_free(metadata: *mut ACameraMetadata);
    fn ACameraDevice_createCaptureRequest(
        device: *const ACameraDevice,
        templateId: ndk_sys::ACameraDevice_request_template,
        request: *mut *mut ACaptureRequest,
    ) -> camera_status_t;
    fn ACameraDevice_createCaptureSession(
        device: *mut ACameraDevice,
        outputs: *const ACaptureSessionOutputContainer,
        callbacks: *const ACameraCaptureSession_stateCallbacks,
        session: *mut *mut ACameraCaptureSession,
    ) -> camera_status_t;
    fn ACameraDevice_close(device: *mut ACameraDevice) -> camera_status_t;
    fn ACaptureSessionOutputContainer_create(
        container: *mut *mut ACaptureSessionOutputContainer,
    ) -> camera_status_t;
    fn ACaptureSessionOutputContainer_add(
        container: *mut ACaptureSessionOutputContainer,
        output: *const ACaptureSessionOutput,
    ) -> camera_status_t;
    fn ACaptureSessionOutputContainer_free(container: *mut ACaptureSessionOutputContainer);
    fn ACaptureSessionOutput_create(
        anw: *mut ACameraWindowType,
        output: *mut *mut ACaptureSessionOutput,
    ) -> camera_status_t;
    fn ACaptureSessionOutput_free(output: *mut ACaptureSessionOutput);
    fn ACameraOutputTarget_create(
        window: *mut ACameraWindowType,
        output: *mut *mut ACameraOutputTarget,
    ) -> camera_status_t;
    fn ACameraOutputTarget_free(output: *mut ACameraOutputTarget);
    fn ACaptureRequest_addTarget(
        request: *mut ACaptureRequest,
        output: *const ACameraOutputTarget,
    ) -> camera_status_t;
    fn ACaptureRequest_free(request: *mut ACaptureRequest);
    fn ACameraCaptureSession_setRepeatingRequest(
        session: *mut ACameraCaptureSession,
        callbacks: *mut ndk_sys::ACameraCaptureSession_captureCallbacks,
        numRequests: c_int,
        requests: *mut *mut ACaptureRequest,
        captureSequenceId: *mut c_int,
    ) -> camera_status_t;
    fn ACameraCaptureSession_stopRepeating(session: *mut ACameraCaptureSession) -> camera_status_t;
    fn ACameraCaptureSession_close(session: *mut ACameraCaptureSession);
}

fn is_ok(status: camera_status_t) -> bool {
    status == camera_status_t::ACAMERA_OK
}

fn camera_status_message(status: camera_status_t, action: &str) -> String {
    let reason = if status == camera_status_t::ACAMERA_ERROR_PERMISSION_DENIED {
        "camera permission denied"
    } else if status == camera_status_t::ACAMERA_ERROR_CAMERA_IN_USE
        || status == camera_status_t::ACAMERA_ERROR_MAX_CAMERA_IN_USE
    {
        "the camera is in use by another app"
    } else if status == camera_status_t::ACAMERA_ERROR_CAMERA_DISABLED {
        "the camera is disabled"
    } else {
        "the camera could not be opened"
    };
    format!("{action}: {reason}")
}

fn check(status: camera_status_t, action: &str) -> Result<(), String> {
    if is_ok(status) {
        Ok(())
    } else {
        Err(camera_status_message(status, action))
    }
}

struct CameraIds {
    ids: Vec<String>,
}

impl CameraIds {
    fn load(manager: *mut ACameraManager) -> Result<Self, String> {
        let mut list: *mut ACameraIdList = null_mut();
        check(
            unsafe { ACameraManager_getCameraIdList(manager, &mut list) },
            "Could not list cameras",
        )?;
        if list.is_null() {
            return Ok(Self { ids: Vec::new() });
        }
        let mut ids = Vec::new();
        unsafe {
            let count = (*list).numCameras.max(0) as usize;
            for index in 0..count {
                let raw = *(*list).cameraIds.add(index);
                if raw.is_null() {
                    continue;
                }
                ids.push(CStr::from_ptr(raw).to_string_lossy().into_owned());
            }
            ACameraManager_deleteCameraIdList(list);
        }
        Ok(Self { ids })
    }
}

fn camera_characteristic_i32(
    manager: *mut ACameraManager,
    camera_id: &CStr,
    tag: acamera_metadata_tag,
) -> Option<i32> {
    let mut metadata: *mut ACameraMetadata = null_mut();
    let status = unsafe {
        ACameraManager_getCameraCharacteristics(manager, camera_id.as_ptr(), &mut metadata)
    };
    if !is_ok(status) || metadata.is_null() {
        return None;
    }
    let mut entry: ACameraMetadata_const_entry = unsafe { std::mem::zeroed() };
    let status = unsafe { ACameraMetadata_getConstEntry(metadata, tag.0, &mut entry) };
    let value = if is_ok(status) && entry.count >= 1 && entry.type_ == 1 {
        let data = unsafe { entry.data.i32_ };
        if data.is_null() {
            None
        } else {
            Some(unsafe { *data })
        }
    } else {
        None
    };
    unsafe { ACameraMetadata_free(metadata) };
    value
}

fn camera_label(manager: *mut ACameraManager, id: &str) -> String {
    let Ok(c_id) = CString::new(id) else {
        return format!("Camera {id}");
    };
    match camera_characteristic_i32(manager, &c_id, acamera_metadata_tag::ACAMERA_LENS_FACING) {
        Some(CAMERA_FACING_BACK) => "Back camera".to_owned(),
        Some(0) => "Front camera".to_owned(),
        Some(2) => "External camera".to_owned(),
        _ => format!("Camera {id}"),
    }
}

pub(crate) fn list_cameras() -> Vec<CameraInfo> {
    let _looper = ThreadLooper::for_thread().unwrap_or_else(ThreadLooper::prepare);
    let manager = unsafe { ACameraManager_create() };
    if manager.is_null() {
        return Vec::new();
    }
    let result = CameraIds::load(manager).map(|list| {
        list.ids
            .into_iter()
            .map(|id| {
                let label = camera_label(manager, &id);
                CameraInfo { id, label }
            })
            .collect()
    });
    unsafe { ACameraManager_delete(manager) };
    result.unwrap_or_default()
}

fn choose_camera(
    manager: *mut ACameraManager,
    ids: &[String],
    requested: Option<&str>,
) -> Result<String, String> {
    if let Some(wanted) = requested
        && ids.iter().any(|id| id == wanted)
    {
        return Ok(wanted.to_owned());
    }
    for id in ids {
        if let Ok(c_id) = CString::new(id.as_str())
            && camera_characteristic_i32(manager, &c_id, acamera_metadata_tag::ACAMERA_LENS_FACING)
                == Some(CAMERA_FACING_BACK)
        {
            return Ok(id.clone());
        }
    }
    ids.first()
        .cloned()
        .ok_or_else(|| "No camera was found on this device".to_owned())
}

unsafe extern "C" fn on_session_closed(
    _context: *mut c_void,
    _session: *mut ACameraCaptureSession,
) {
}
unsafe extern "C" fn on_session_ready(_context: *mut c_void, _session: *mut ACameraCaptureSession) {
}
unsafe extern "C" fn on_session_active(
    _context: *mut c_void,
    _session: *mut ACameraCaptureSession,
) {
}
unsafe extern "C" fn on_device_disconnected(_context: *mut c_void, _device: *mut ACameraDevice) {}
unsafe extern "C" fn on_device_error(
    _context: *mut c_void,
    _device: *mut ACameraDevice,
    _error: c_int,
) {
}

struct CameraResources {
    session: *mut ACameraCaptureSession,
    request: *mut ACaptureRequest,
    target: *mut ACameraOutputTarget,
    output: *mut ACaptureSessionOutput,
    container: *mut ACaptureSessionOutputContainer,
    device: *mut ACameraDevice,
    manager: *mut ACameraManager,
}

impl CameraResources {
    fn new(manager: *mut ACameraManager) -> Self {
        Self {
            session: null_mut(),
            request: null_mut(),
            target: null_mut(),
            output: null_mut(),
            container: null_mut(),
            device: null_mut(),
            manager,
        }
    }
}

impl Drop for CameraResources {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                ACameraCaptureSession_stopRepeating(self.session);
                ACameraCaptureSession_close(self.session);
            }
            if !self.request.is_null() {
                ACaptureRequest_free(self.request);
            }
            if !self.target.is_null() {
                ACameraOutputTarget_free(self.target);
            }
            if !self.output.is_null() {
                ACaptureSessionOutput_free(self.output);
            }
            if !self.container.is_null() {
                ACaptureSessionOutputContainer_free(self.container);
            }
            if !self.device.is_null() {
                ACameraDevice_close(self.device);
            }
            if !self.manager.is_null() {
                ACameraManager_delete(self.manager);
            }
        }
    }
}

pub(crate) fn run(camera: Option<String>, shared: SharedRef, stop: Arc<AtomicBool>) {
    match run_inner(camera, &shared, &stop) {
        Ok(()) => {}
        Err(err) => fail(&shared, err),
    }
}

fn run_inner(
    camera: Option<String>,
    shared: &SharedRef,
    stop: &Arc<AtomicBool>,
) -> Result<(), String> {
    let looper = ThreadLooper::prepare();

    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        match camera_permission_granted() {
            Ok(true) => break,
            Ok(false) => {
                set_status(shared, ScanStatus::PermissionNeeded);
                thread::sleep(Duration::from_millis(120));
            }
            Err(err) => return Err(err),
        }
    }

    let manager = unsafe { ACameraManager_create() };
    if manager.is_null() {
        return Err("Could not access the Android camera service".into());
    }
    let mut resources = CameraResources::new(manager);

    let ids = CameraIds::load(manager)?;
    let selected = choose_camera(manager, &ids.ids, camera.as_deref())?;
    let camera_id =
        CString::new(selected.as_str()).map_err(|_| "Invalid camera identifier".to_owned())?;

    let facing = camera_characteristic_i32(
        manager,
        &camera_id,
        acamera_metadata_tag::ACAMERA_LENS_FACING,
    )
    .unwrap_or(1);
    let sensor_orientation = camera_characteristic_i32(
        manager,
        &camera_id,
        acamera_metadata_tag::ACAMERA_SENSOR_ORIENTATION,
    )
    .unwrap_or(90);
    let rotation = if facing == 0 {
        (360 - sensor_orientation.rem_euclid(360)) % 360
    } else {
        sensor_orientation.rem_euclid(360)
    } as u32;
    let mirror = facing == 0;

    let reader = ImageReader::new(
        CAPTURE_WIDTH,
        CAPTURE_HEIGHT,
        ImageFormat::YUV_420_888,
        MAX_IMAGES,
    )
    .map_err(|err| format!("Could not create the camera image queue: {err:?}"))?;
    let window = reader
        .window()
        .map_err(|err| format!("Could not create the camera preview window: {err:?}"))?;
    let window_ptr = window.ptr().as_ptr().cast::<ACameraWindowType>();

    let mut device_callbacks = ACameraDevice_StateCallbacks {
        context: null_mut(),
        onDisconnected: Some(on_device_disconnected),
        onError: Some(on_device_error),
    };
    let mut device: *mut ACameraDevice = null_mut();
    check(
        unsafe {
            ACameraManager_openCamera(
                manager,
                camera_id.as_ptr(),
                &mut device_callbacks,
                &mut device,
            )
        },
        "Could not open the camera",
    )?;
    resources.device = device;

    let session_callbacks = ACameraCaptureSession_stateCallbacks {
        context: null_mut(),
        onClosed: Some(on_session_closed),
        onReady: Some(on_session_ready),
        onActive: Some(on_session_active),
    };

    let mut container: *mut ACaptureSessionOutputContainer = null_mut();
    check(
        unsafe { ACaptureSessionOutputContainer_create(&mut container) },
        "Could not prepare the camera session",
    )?;
    resources.container = container;

    let mut output: *mut ACaptureSessionOutput = null_mut();
    check(
        unsafe { ACaptureSessionOutput_create(window_ptr, &mut output) },
        "Could not connect the camera output",
    )?;
    resources.output = output;
    check(
        unsafe { ACaptureSessionOutputContainer_add(container, output) },
        "Could not attach the camera output",
    )?;

    let mut session: *mut ACameraCaptureSession = null_mut();
    check(
        unsafe {
            ACameraDevice_createCaptureSession(device, container, &session_callbacks, &mut session)
        },
        "Could not start the camera session",
    )?;
    resources.session = session;

    let mut request: *mut ACaptureRequest = null_mut();
    check(
        unsafe {
            ACameraDevice_createCaptureRequest(
                device,
                ndk_sys::ACameraDevice_request_template::TEMPLATE_PREVIEW,
                &mut request,
            )
        },
        "Could not create the camera preview request",
    )?;
    resources.request = request;

    let mut target: *mut ACameraOutputTarget = null_mut();
    check(
        unsafe { ACameraOutputTarget_create(window_ptr, &mut target) },
        "Could not attach the camera preview target",
    )?;
    resources.target = target;
    check(
        unsafe { ACaptureRequest_addTarget(request, target) },
        "Could not configure the camera request",
    )?;
    check(
        unsafe {
            ACameraCaptureSession_setRepeatingRequest(
                session,
                null_mut(),
                1,
                &mut request,
                null_mut(),
            )
        },
        "Could not start the camera preview",
    )?;

    let started = Instant::now();
    let mut published_frame = false;
    let mut last_frame = Instant::now() - FRAME_INTERVAL;
    while !stop.load(Ordering::Relaxed) {
        // Pump camera callbacks on this thread's looper.
        let _ = looper.poll_once_timeout(Duration::from_millis(0));

        match reader.acquire_latest_image() {
            Ok(AcquireResult::Image(image)) => {
                if last_frame.elapsed() >= FRAME_INTERVAL
                    && let Some((width, height, rgb)) = image_to_rgb(&image, rotation, mirror)
                {
                    let (width, height, rgb) =
                        crate::fit_rgb(rgb, width, height, CAPTURE_WIDTH as u32);
                    publish_frame(shared, width, height, rgb);
                    published_frame = true;
                    last_frame = Instant::now();
                }
            }
            Ok(_) => {
                thread::sleep(Duration::from_millis(8));
            }
            Err(err) => {
                return Err(format!("Camera frame acquisition failed: {err:?}"));
            }
        }
        if !published_frame && started.elapsed() > Duration::from_secs(8) {
            return Err(
                "The camera did not deliver any video frames. Check camera access and \
                 whether another app is using the camera."
                    .into(),
            );
        }
        thread::sleep(Duration::from_millis(8));
    }

    drop(resources);
    drop(window);
    drop(reader);
    Ok(())
}

fn clamp_u8(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}

/// Convert one YUV_420_888 frame to RGB, then rotate it into display
/// orientation and optionally mirror it for front-facing cameras.
fn image_to_rgb(
    image: &ndk::media::image_reader::Image,
    rotation: u32,
    mirror: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    let width = image.width().ok()? as usize;
    let height = image.height().ok()? as usize;
    if width == 0 || height == 0 {
        return None;
    }
    let y_plane = image.plane_data(0).ok()?;
    let u_plane = image.plane_data(1).ok()?;
    let v_plane = image.plane_data(2).ok()?;
    let y_stride = image.plane_row_stride(0).ok()? as usize;
    let y_pixel = image.plane_pixel_stride(0).ok()? as usize;
    let u_stride = image.plane_row_stride(1).ok()? as usize;
    let u_pixel = image.plane_pixel_stride(1).ok()? as usize;
    let v_stride = image.plane_row_stride(2).ok()? as usize;
    let v_pixel = image.plane_pixel_stride(2).ok()? as usize;

    let mut rgb = vec![0u8; width * height * 3];
    for y in 0..height {
        let y_row = y * y_stride;
        let uv_row = y / 2;
        for x in 0..width {
            let y_index = y_row + x * y_pixel;
            let u_index = uv_row * u_stride + (x / 2) * u_pixel;
            let v_index = uv_row * v_stride + (x / 2) * v_pixel;
            let luma = y_plane.get(y_index).copied().unwrap_or(16) as i32;
            let u = u_plane.get(u_index).copied().unwrap_or(128) as i32 - 128;
            let v = v_plane.get(v_index).copied().unwrap_or(128) as i32 - 128;
            let r = clamp_u8(luma + ((1436 * v) >> 10));
            let g = clamp_u8(luma - ((352 * u + 731 * v) >> 10));
            let b = clamp_u8(luma + ((1815 * u) >> 10));
            let offset = (y * width + x) * 3;
            rgb[offset] = r;
            rgb[offset + 1] = g;
            rgb[offset + 2] = b;
        }
    }

    Some(rotate_rgb(rgb, width, height, rotation, mirror))
}
