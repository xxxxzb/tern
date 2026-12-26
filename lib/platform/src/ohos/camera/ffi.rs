use std::ffi::{c_char, c_void};

#[repr(C)]
pub struct Manager {
	_opaque: [u8; 0],
}
#[repr(C)]
pub struct Input {
	_opaque: [u8; 0],
}
#[repr(C)]
pub struct Session {
	_opaque: [u8; 0],
}
#[repr(C)]
pub struct Preview {
	_opaque: [u8; 0],
}
#[repr(C)]
pub struct Options {
	_opaque: [u8; 0],
}
#[repr(C)]
pub struct Receiver {
	_opaque: [u8; 0],
}
#[repr(C)]
pub struct Image {
	_opaque: [u8; 0],
}
#[repr(C)]
pub struct Buffer {
	_opaque: [u8; 0],
}

pub const BACK: i32 = 1;
pub const YUV_420_SP: i32 = 1003;
pub const CONTINUOUS_AUTO: i32 = 1;

#[repr(C)]
pub struct Device {
	pub id:         *mut c_char,
	pub position:   i32,
	pub kind:       i32,
	pub connection: i32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Size {
	pub width:  u32,
	pub height: u32,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Profile {
	pub format: i32,
	pub size:   Size,
}

#[repr(C)]
pub struct Capability {
	pub profiles:       *mut *mut Profile,
	pub count:          u32,
	pub photos:         *mut *mut Profile,
	pub photo_count:    u32,
	pub videos:         *mut *mut c_void,
	pub video_count:    u32,
	pub metadata:       *mut *mut i32,
	pub metadata_count: u32,
}

#[derive(Default)]
#[repr(C)]
pub struct BufferData {
	pub row_stride:   *mut i32,
	pub pixel_stride: *mut i32,
	pub count:        i32,
	pub size:         usize,
	pub buffer:       *mut Buffer,
}

#[link(name = "ability_access_control")]
unsafe extern "C" {
	pub fn OH_AT_CheckSelfPermission(permission: *const c_char) -> bool;
}

#[link(name = "ohcamera")]
unsafe extern "C" {
	pub fn OH_Camera_GetCameraManager(manager: *mut *mut Manager) -> i32;
	pub fn OH_Camera_DeleteCameraManager(manager: *mut Manager) -> i32;
	pub fn OH_CameraManager_GetSupportedCameras(
		manager: *mut Manager,
		devices: *mut *mut Device,
		count: *mut u32,
	) -> i32;
	pub fn OH_CameraManager_DeleteSupportedCameras(
		manager: *mut Manager,
		devices: *mut Device,
		count: u32,
	) -> i32;
	pub fn OH_CameraManager_GetSupportedCameraOutputCapability(
		manager: *mut Manager,
		device: *const Device,
		caps: *mut *mut Capability,
	) -> i32;
	pub fn OH_CameraManager_DeleteSupportedCameraOutputCapability(
		manager: *mut Manager,
		caps: *mut Capability,
	) -> i32;
	pub fn OH_CameraManager_CreateCameraInput(
		manager: *mut Manager,
		device: *const Device,
		input: *mut *mut Input,
	) -> i32;
	pub fn OH_CameraInput_Open(input: *mut Input) -> i32;
	pub fn OH_CameraInput_Release(input: *mut Input) -> i32;
	pub fn OH_CameraManager_CreatePreviewOutput(
		manager: *mut Manager,
		profile: *const Profile,
		surface: *const c_char,
		output: *mut *mut Preview,
	) -> i32;
	pub fn OH_PreviewOutput_Release(output: *mut Preview) -> i32;
	pub fn OH_PreviewOutput_GetPreviewRotationWithoutDisplayRotation(
		output: *mut Preview,
		angle: *mut u32,
	) -> i32;
	pub fn OH_CameraManager_CreateCaptureSession(
		manager: *mut Manager,
		session: *mut *mut Session,
	) -> i32;
	pub fn OH_CaptureSession_BeginConfig(session: *mut Session) -> i32;
	pub fn OH_CaptureSession_AddInput(session: *mut Session, input: *mut Input) -> i32;
	pub fn OH_CaptureSession_AddPreviewOutput(session: *mut Session, preview: *mut Preview) -> i32;
	pub fn OH_CaptureSession_CommitConfig(session: *mut Session) -> i32;
	pub fn OH_CaptureSession_SetFocusMode(session: *mut Session, mode: i32) -> i32;
	pub fn OH_CaptureSession_Start(session: *mut Session) -> i32;
	pub fn OH_CaptureSession_Stop(session: *mut Session) -> i32;
	pub fn OH_CaptureSession_Release(session: *mut Session) -> i32;
}

#[link(name = "image_receiver")]
unsafe extern "C" {
	pub fn OH_ImageReceiverOptions_Create(options: *mut *mut Options) -> i32;
	pub fn OH_ImageReceiverOptions_SetSize(options: *mut Options, size: Size) -> i32;
	pub fn OH_ImageReceiverOptions_SetCapacity(options: *mut Options, capacity: i32) -> i32;
	pub fn OH_ImageReceiverOptions_Release(options: *mut Options) -> i32;
	pub fn OH_ImageReceiverNative_Create(options: *mut Options, receiver: *mut *mut Receiver)
	-> i32;
	pub fn OH_ImageReceiverNative_GetReceivingSurfaceId(
		receiver: *mut Receiver,
		id: *mut u64,
	) -> i32;
	pub fn OH_ImageReceiverNative_OnImageArrive(
		receiver: *mut Receiver,
		callback: extern "C" fn(*mut Receiver, *mut c_void),
		token: *mut c_void,
	) -> i32;
	pub fn OH_ImageReceiverNative_OffImageArrive(
		receiver: *mut Receiver,
		callback: extern "C" fn(*mut Receiver, *mut c_void),
	) -> i32;
	pub fn OH_ImageReceiverNative_ReadLatestImage(
		receiver: *mut Receiver,
		image: *mut *mut Image,
	) -> i32;
	pub fn OH_ImageReceiverNative_Release(receiver: *mut Receiver) -> i32;
}

#[link(name = "ohimage")]
unsafe extern "C" {
	pub fn OH_ImageNative_GetImageSize(image: *mut Image, size: *mut Size) -> i32;
	pub fn OH_ImageNative_GetFormat(image: *mut Image, format: *mut i32) -> i32;
	pub fn OH_ImageNative_GetBufferData(image: *mut Image, data: *mut BufferData) -> i32;
	pub fn OH_ImageNative_Release(image: *mut Image) -> i32;
}

#[link(name = "native_buffer")]
unsafe extern "C" {
	pub fn OH_NativeBuffer_Map(buffer: *mut Buffer, address: *mut *mut u8) -> i32;
	pub fn OH_NativeBuffer_MapPlanes(
		buffer: *mut Buffer,
		address: *mut *mut u8,
		planes: *mut super::yuv::Layout,
	) -> i32;
	pub fn OH_NativeBuffer_Unmap(buffer: *mut Buffer) -> i32;
}
