use std::{
	ffi::{CString, c_void},
	ptr, slice,
	sync::OnceLock,
};

use ffi::*;

pub use super::stream::Camera;
use super::{CameraConfig, CameraError, Frame, frame, stream, yuv};

#[path = "camera/ffi.rs"]
mod ffi;

type Requester = fn(Box<dyn FnOnce(bool) + Send>);
static REQUEST: OnceLock<Requester> = OnceLock::new();

/// Install the host's `ArkTS` camera prompt once. Complete the callback even
/// when the system dismisses the request or the ability closes.
pub fn set_permission_requester(request: Requester) {
	let _ = REQUEST.set(request);
}

pub fn access() -> bool {
	// SAFETY: the permission is a static, nul-terminated string.
	unsafe { OH_AT_CheckSelfPermission(c"ohos.permission.CAMERA".as_ptr()) }
}

pub fn request_access(done: impl FnOnce(bool) + Send + 'static) {
	if access() {
		done(true);
	} else if let Some(request) = REQUEST.get() {
		request(Box::new(done));
	} else {
		tracing::warn!("no camera permission prompt registered");
		done(false);
	}
}

extern "C" fn arrived(_: *mut Receiver, token: *mut c_void) {
	stream::arrived(token.addr());
}

pub fn open(
	config: CameraConfig,
	sink: impl FnMut(Frame) + Send + 'static,
) -> Result<Camera, CameraError> {
	stream::open(
		move |token| {
			if !access() {
				return Err(CameraError::Denied);
			}
			let mut capture = Capture::start(token)?;
			Ok(move || capture.latest(config))
		},
		sink,
	)
}

#[derive(Default)]
struct Capture {
	manager:  *mut Manager,
	devices:  *mut Device,
	count:    u32,
	caps:     *mut Capability,
	input:    *mut Input,
	options:  *mut Options,
	receiver: *mut Receiver,
	output:   *mut Preview,
	session:  *mut Session,
	rotation: u32,
	warned:   bool,
}

impl Drop for Capture {
	fn drop(&mut self) {
		// SAFETY: only successful creation calls populate these handles.
		// The session stops before any of its input or output resources go away.
		unsafe {
			if !self.session.is_null() {
				OH_CaptureSession_Stop(self.session);
				OH_CaptureSession_Release(self.session);
			}
			if !self.output.is_null() {
				OH_PreviewOutput_Release(self.output);
			}
			if !self.input.is_null() {
				OH_CameraInput_Release(self.input);
			}
			if !self.receiver.is_null() {
				OH_ImageReceiverNative_OffImageArrive(self.receiver, arrived);
				OH_ImageReceiverNative_Release(self.receiver);
			}
			if !self.options.is_null() {
				OH_ImageReceiverOptions_Release(self.options);
			}
			if !self.caps.is_null() {
				OH_CameraManager_DeleteSupportedCameraOutputCapability(self.manager, self.caps);
			}
			if !self.devices.is_null() {
				OH_CameraManager_DeleteSupportedCameras(self.manager, self.devices, self.count);
			}
			if !self.manager.is_null() {
				OH_Camera_DeleteCameraManager(self.manager);
			}
		}
	}
}

fn check(code: i32, operation: &str) -> Result<(), CameraError> {
	if code == 0 {
		Ok(())
	} else {
		Err(CameraError::Failed(format!("{operation}: {code}")))
	}
}

impl Capture {
	fn select(&mut self) -> Result<Profile, CameraError> {
		// SAFETY: the manager owns both arrays and reports their lengths.
		// No pointer escapes the capture's lifetime. The chosen profile is
		// copied.
		unsafe {
			check(OH_Camera_GetCameraManager(&mut self.manager), "camera manager")?;
			check(
				OH_CameraManager_GetSupportedCameras(self.manager, &mut self.devices, &mut self.count),
				"listing cameras",
			)?;
			if self.devices.is_null() || self.count == 0 {
				return Err(CameraError::NoCamera);
			}
			let devices = slice::from_raw_parts(self.devices, self.count as usize);
			let device = devices
				.iter()
				.find(|d| d.position == BACK)
				.unwrap_or(&devices[0]);
			check(
				OH_CameraManager_GetSupportedCameraOutputCapability(
					self.manager,
					device,
					&mut self.caps,
				),
				"preview capabilities",
			)?;
			let caps = self.caps.as_ref().ok_or(CameraError::NoCamera)?;
			if caps.profiles.is_null() || caps.count == 0 {
				return Err(CameraError::NoCamera);
			}
			let profile = slice::from_raw_parts(caps.profiles, caps.count as usize)
				.iter()
				.filter_map(|p| p.as_ref())
				.filter(|p| p.format == YUV_420_SP)
				.min_by_key(|p| p.size.width.abs_diff(1280) + p.size.height.abs_diff(720))
				.copied()
				.ok_or_else(|| CameraError::Failed("no YUV camera preview".into()))?;
			check(
				OH_CameraManager_CreateCameraInput(self.manager, device, &mut self.input),
				"camera input",
			)?;
			Ok(profile)
		}
	}

	fn start(token: usize) -> Result<Self, CameraError> {
		let mut c = Self::default();
		let profile = c.select()?;
		// SAFETY: creation calls write the owned handles before use. The surface
		// name and profile are live through CreatePreviewOutput.
		unsafe {
			check(OH_CameraInput_Open(c.input), "opening camera")?;
			check(OH_ImageReceiverOptions_Create(&mut c.options), "receiver options")?;
			check(OH_ImageReceiverOptions_SetSize(c.options, profile.size), "preview size")?;
			check(OH_ImageReceiverOptions_SetCapacity(c.options, 3), "preview capacity")?;
			check(OH_ImageReceiverNative_Create(c.options, &mut c.receiver), "image receiver")?;
			let mut id = 0;
			check(
				OH_ImageReceiverNative_GetReceivingSurfaceId(c.receiver, &mut id),
				"preview surface",
			)?;
			let surface = CString::new(id.to_string()).expect("decimal surface ID");
			check(
				OH_CameraManager_CreatePreviewOutput(
					c.manager,
					&profile,
					surface.as_ptr(),
					&mut c.output,
				),
				"preview output",
			)?;
			check(
				OH_CameraManager_CreateCaptureSession(c.manager, &mut c.session),
				"capture session",
			)?;
			check(OH_CaptureSession_BeginConfig(c.session), "configuring camera")?;
			check(OH_CaptureSession_AddInput(c.session, c.input), "adding camera")?;
			check(OH_CaptureSession_AddPreviewOutput(c.session, c.output), "adding preview")?;
			check(OH_CaptureSession_CommitConfig(c.session), "committing camera configuration")?;
			check(
				OH_PreviewOutput_GetPreviewRotationWithoutDisplayRotation(c.output, &mut c.rotation),
				"preview rotation",
			)?;
			OH_CaptureSession_SetFocusMode(c.session, CONTINUOUS_AUTO);
			check(
				OH_ImageReceiverNative_OnImageArrive(
					c.receiver,
					arrived,
					ptr::without_provenance_mut(token),
				),
				"preview listener",
			)?;
			check(OH_CaptureSession_Start(c.session), "starting preview")?;
		}
		Ok(c)
	}

	fn latest(&mut self, config: CameraConfig) -> Option<Frame> {
		let mut image = ptr::null_mut();
		// SAFETY: the worker owns the receiver and releases each acquired image
		// after copying its pixels, before the sink runs.
		unsafe {
			if OH_ImageReceiverNative_ReadLatestImage(self.receiver, &mut image) != 0
				|| image.is_null()
			{
				return None;
			}
			let result = convert(image, self.rotation, config);
			OH_ImageNative_Release(image);
			if result.is_none() && !self.warned {
				tracing::warn!("cannot read camera preview buffer");
				self.warned = true;
			}
			result
		}
	}
}

unsafe fn convert(image: *mut Image, rotation: u32, config: CameraConfig) -> Option<Frame> {
	let mut size = Size::default();
	let mut format = 0;
	let mut data = BufferData::default();
	let mut layout = yuv::Layout::default();
	let mut address = ptr::null_mut();
	// SAFETY: the caller holds the acquired image, which owns the buffer.
	// It holds count stride entries and data.size bytes while mapped.
	unsafe {
		if OH_ImageNative_GetImageSize(image, &mut size) != 0
			|| OH_ImageNative_GetFormat(image, &mut format) != 0
			|| OH_ImageNative_GetBufferData(image, &mut data) != 0
			|| data.buffer.is_null()
			|| data.size > isize::MAX as usize
		{
			return None;
		}
		let mapped = OH_NativeBuffer_MapPlanes(data.buffer, &mut address, &mut layout) == 0;
		if !mapped || layout.count < 2 {
			let stride = if data.count > 0 && !data.row_stride.is_null() {
				u32::try_from(*data.row_stride).unwrap_or_default()
			} else {
				0
			};
			if !mapped && OH_NativeBuffer_Map(data.buffer, &mut address) != 0 {
				return None;
			}
			layout = yuv::Layout::packed(stride, size.height);
		}
		let picture = if address.is_null() {
			None
		} else {
			let bytes = slice::from_raw_parts(address, data.size);
			layout
				.decode(bytes, size.width, size.height, format)
				.map(|planes| frame(&planes, rotation, config))
		};
		OH_NativeBuffer_Unmap(data.buffer);
		picture
	}
}
