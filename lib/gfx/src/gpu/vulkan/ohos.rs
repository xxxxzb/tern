//! VK_OHOS_surface from the Native SDK's vulkan_ohos.h, absent in ash 0.38.

use std::{
	ffi::{CStr, c_void},
	ptr::{self, NonNull},
};

use ash::vk;

pub const EXTENSION: &CStr = c"VK_OHOS_surface";

#[repr(C)]
pub struct CreateInfo {
	ty:     vk::StructureType,
	next:   *const c_void,
	flags:  vk::Flags,
	window: *mut c_void,
}

pub type Create = unsafe extern "system" fn(
	vk::Instance,
	*const CreateInfo,
	*const vk::AllocationCallbacks<'_>,
	*mut vk::SurfaceKHR,
) -> vk::Result;

pub fn load(entry: &ash::Entry, instance: vk::Instance) -> Option<Create> {
	// SAFETY: the instance enabled VK_OHOS_surface. The SDK defines its command
	// with this ABI.
	unsafe {
		let create = entry.get_instance_proc_addr(instance, c"vkCreateSurfaceOHOS".as_ptr())?;
		Some(std::mem::transmute::<unsafe extern "system" fn(), Create>(create))
	}
}

pub unsafe fn surface(
	create: Create,
	instance: vk::Instance,
	window: NonNull<c_void>,
) -> Result<vk::SurfaceKHR, vk::Result> {
	let info = CreateInfo {
		ty:     vk::StructureType::from_raw(1_000_685_000),
		next:   ptr::null(),
		flags:  0,
		window: window.as_ptr(),
	};
	let mut surface = vk::SurfaceKHR::null();
	// SAFETY: the function belongs to this live instance, window outlives the
	// surface and both pointers refer to initialized storage for the entire
	// synchronous call.
	unsafe { create(instance, &info, ptr::null(), &mut surface) }.result()?;
	Ok(surface)
}
