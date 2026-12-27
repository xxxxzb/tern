use std::ffi::{CStr, c_char};

use parking_lot::Mutex;

type Request = extern "C" fn() -> bool;
static SCANNER: Mutex<Option<Request>> = Mutex::new(None);

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_set_scanner(request: Option<Request>) {
	*SCANNER.lock() = request;
}

pub(super) fn request() -> bool {
	let request = *SCANNER.lock();
	request.is_some_and(|request| request())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_open_url(url: *const c_char) -> bool {
	if url.is_null() {
		return false;
	}
	// SAFETY: the NUL-terminated buffer lives through the call.
	if let Ok(url) = unsafe { CStr::from_ptr(url) }.to_str()
		&& super::is_pair_link(url)
	{
		stencil_platform::ohos::Proxy.open_url(url.trim().to_owned());
		return true;
	}
	false
}
