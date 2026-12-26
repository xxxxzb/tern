use std::ffi::{CStr, CString, c_char, c_int, c_uint};

use stencil_filetype::clipboard::Text;

use crate::ClipboardData;

#[repr(C)]
struct Pasteboard([u8; 0]);
#[repr(C)]
struct Data([u8; 0]);
#[repr(C)]
struct Record([u8; 0]);
#[repr(C)]
struct PlainText([u8; 0]);
#[repr(C)]
struct Html([u8; 0]);

#[link(name = "pasteboard")]
unsafe extern "C" {
	fn OH_Pasteboard_Create() -> *mut Pasteboard;
	fn OH_Pasteboard_Destroy(board: *mut Pasteboard);
	fn OH_Pasteboard_GetMimeTypes(board: *mut Pasteboard, count: *mut c_uint) -> *mut *mut c_char;
	fn OH_Pasteboard_GetData(board: *mut Pasteboard, status: *mut c_int) -> *mut Data;
	fn OH_Pasteboard_SetData(board: *mut Pasteboard, data: *mut Data) -> c_int;
	fn OH_Pasteboard_ClearData(board: *mut Pasteboard) -> c_int;
}

#[link(name = "udmf")]
unsafe extern "C" {
	fn OH_UdmfData_Create() -> *mut Data;
	fn OH_UdmfData_Destroy(data: *mut Data);
	fn OH_UdmfData_GetPrimaryPlainText(data: *mut Data, text: *mut PlainText) -> c_int;
	fn OH_UdmfData_GetPrimaryHtml(data: *mut Data, html: *mut Html) -> c_int;
	fn OH_UdmfData_AddRecord(data: *mut Data, record: *mut Record) -> c_int;
	fn OH_UdmfRecord_Create() -> *mut Record;
	fn OH_UdmfRecord_Destroy(record: *mut Record);
	fn OH_UdmfRecord_AddPlainText(record: *mut Record, text: *mut PlainText) -> c_int;
	fn OH_UdmfRecord_AddHtml(record: *mut Record, html: *mut Html) -> c_int;
	fn OH_UdsPlainText_Create() -> *mut PlainText;
	fn OH_UdsPlainText_Destroy(text: *mut PlainText);
	fn OH_UdsPlainText_GetContent(text: *mut PlainText) -> *const c_char;
	fn OH_UdsPlainText_SetContent(text: *mut PlainText, content: *const c_char) -> c_int;
	fn OH_UdsHtml_Create() -> *mut Html;
	fn OH_UdsHtml_Destroy(html: *mut Html);
	fn OH_UdsHtml_GetContent(html: *mut Html) -> *const c_char;
	fn OH_UdsHtml_GetPlainContent(html: *mut Html) -> *const c_char;
	fn OH_UdsHtml_SetContent(html: *mut Html, content: *const c_char) -> c_int;
	fn OH_UdsHtml_SetPlainContent(html: *mut Html, content: *const c_char) -> c_int;
}

struct Owned<T>(*mut T, unsafe extern "C" fn(*mut T));

impl<T> Drop for Owned<T> {
	fn drop(&mut self) {
		// SAFETY: owned pairs a unique non-null handle with its matching
		// destructor.
		unsafe { (self.1)(self.0) }
	}
}

unsafe fn owned<T>(ptr: *mut T, destroy: unsafe extern "C" fn(*mut T)) -> Option<Owned<T>> {
	if ptr.is_null() {
		tracing::warn!("HarmonyOS clipboard returned a null handle");
		return None;
	}
	Some(Owned(ptr, destroy))
}

fn check(status: c_int) -> Option<()> {
	match status {
		0 => return Some(()),
		201 => tracing::warn!(status, "HarmonyOS clipboard permission denied"),
		_ => tracing::warn!(status, "HarmonyOS clipboard operation failed"),
	}
	None
}

fn access<T: Default>(f: impl FnOnce(*mut Pasteboard) -> Option<T>) -> T {
	// SAFETY: Create returns a new pasteboard, kept alive for this call.
	let board = unsafe { owned(OH_Pasteboard_Create(), OH_Pasteboard_Destroy) };
	board.and_then(|board| f(board.0)).unwrap_or_default()
}

unsafe fn copy_string(ptr: *const c_char) -> Option<String> {
	if ptr.is_null() {
		return None;
	}
	// SAFETY: callers keep the SDK owner of this NUL-terminated string alive
	// until copied.
	Some(
		unsafe { CStr::from_ptr(ptr) }
			.to_string_lossy()
			.into_owned(),
	)
}

pub(super) fn read() -> ClipboardData {
	access(|board| {
		let mut status = 0;
		let mut result = ClipboardData::default();
		// SAFETY: GetData returns owned data on success. The output objects
		// outlive all accesses to their borrowed content, which we copy before
		// returning.
		unsafe {
			let data = OH_Pasteboard_GetData(board, &raw mut status);
			check(status)?;
			let data = owned(data, OH_UdmfData_Destroy)?;
			let text = owned(OH_UdsPlainText_Create(), OH_UdsPlainText_Destroy)?;
			if OH_UdmfData_GetPrimaryPlainText(data.0, text.0) == 0 {
				result.text = copy_string(OH_UdsPlainText_GetContent(text.0));
			}
			let html = owned(OH_UdsHtml_Create(), OH_UdsHtml_Destroy)?;
			if OH_UdmfData_GetPrimaryHtml(data.0, html.0) == 0 {
				result.html = copy_string(OH_UdsHtml_GetContent(html.0));
				if result.text.is_none() {
					result.text = copy_string(OH_UdsHtml_GetPlainContent(html.0));
				}
			}
		}
		Some(result)
	})
}

pub(super) fn types(paste: Option<&ClipboardData>) -> Vec<String> {
	if let Some(data) = paste {
		let mut types = Vec::new();
		if data.text.is_some() {
			types.push(stencil_filetype::mime::TEXT_PLAIN.to_owned());
		}
		if data.html.is_some() {
			types.push(stencil_filetype::mime::TEXT_HTML.to_owned());
		}
		return types;
	}
	access(|board| {
		let mut count = 0;
		let mut types = Vec::new();
		// SAFETY: the pasteboard owns both the array of count entries and its
		// strings until the next query or destruction. This handle is private.
		unsafe {
			let names = OH_Pasteboard_GetMimeTypes(board, &raw mut count);
			if !names.is_null() {
				for &name in std::slice::from_raw_parts(names, count as usize) {
					if let Some(name) = copy_string(name)
						&& !types.contains(&name)
					{
						types.push(name);
					}
				}
			}
		}
		Some(types)
	})
}

pub(super) fn flavors(requested: &[&str], paste: Option<&ClipboardData>) -> Vec<(String, Vec<u8>)> {
	if !requested.iter().any(|name| Text::from_mime(name).is_some()) {
		return Vec::new();
	}
	let mut data = std::cell::LazyCell::new(|| paste.cloned().unwrap_or_else(read));
	types(paste)
		.into_iter()
		.filter(|name| requested.contains(&name.as_str()))
		.filter_map(|name| {
			let value = match Text::from_mime(&name)? {
				Text::Plain => data.text.take(),
				Text::Html => data.html.take(),
			}?;
			Some((name, value.into_bytes()))
		})
		.collect()
}

pub(super) fn write(data: &ClipboardData) {
	if data.is_empty() {
		// SAFETY: access keeps the board alive throughout ClearData.
		access(|board| check(unsafe { OH_Pasteboard_ClearData(board) }));
		return;
	}
	let mut text = data.text.as_deref();
	let mut html = data.html.as_deref();
	let mut unsupported = data.image.is_some() || data.svg_image.is_some() || !data.files.is_empty();
	for (name, bytes) in &data.custom {
		match (Text::from_mime(name), std::str::from_utf8(bytes)) {
			(Some(Text::Plain), Ok(value)) => text = text.or(Some(value)),
			(Some(Text::Html), Ok(value)) => html = html.or(Some(value)),
			_ => unsupported = true,
		}
	}
	if unsupported {
		tracing::warn!("HarmonyOS clipboard writes support only UTF-8 text/plain and text/html");
	}
	if text.is_none() && html.is_none() {
		return;
	}
	let (Ok(text), Ok(html)) =
		(text.map(CString::new).transpose(), html.map(CString::new).transpose())
	else {
		tracing::warn!("HarmonyOS clipboard cannot represent embedded NULs");
		return;
	};
	access(|board| {
		// SAFETY: each Create returns an owned handle. Setters copy the C
		// strings, Add retains the underlying entries, and SetData borrows the
		// completed data.
		unsafe {
			let data = owned(OH_UdmfData_Create(), OH_UdmfData_Destroy)?;
			let record = owned(OH_UdmfRecord_Create(), OH_UdmfRecord_Destroy)?;
			if let Some(value) = &text {
				let plain = owned(OH_UdsPlainText_Create(), OH_UdsPlainText_Destroy)?;
				check(OH_UdsPlainText_SetContent(plain.0, value.as_ptr()))?;
				check(OH_UdmfRecord_AddPlainText(record.0, plain.0))?;
			}
			if let Some(value) = &html {
				let markup = owned(OH_UdsHtml_Create(), OH_UdsHtml_Destroy)?;
				check(OH_UdsHtml_SetContent(markup.0, value.as_ptr()))?;
				if let Some(text) = &text {
					check(OH_UdsHtml_SetPlainContent(markup.0, text.as_ptr()))?;
				}
				check(OH_UdmfRecord_AddHtml(record.0, markup.0))?;
			}
			check(OH_UdmfData_AddRecord(data.0, record.0))?;
			check(OH_Pasteboard_SetData(board, data.0))
		}
	});
}
