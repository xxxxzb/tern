use std::ffi::{CString, c_char};

use parking_lot::Mutex;

use super::{Message, picker, post, send_event};
use crate::{DialogId, DialogResult, Event, HostError};

type Dispatch = extern "C" fn(*const c_char, *const *const c_char, usize) -> bool;

#[cfg(feature = "camera")]
type Permission = Box<dyn FnOnce(bool) + Send>;

enum Pending {
	Pick,
	Reading,
	Message(usize),
	Edit,
	#[cfg(feature = "camera")]
	Camera(Vec<Permission>),
}

impl Pending {
	fn cancel(self, id: DialogId) {
		match self {
			Self::Pick | Self::Reading => picker::answer(id, Vec::new()),
			Self::Message(_) => send_event(Event::Dialog { id, result: DialogResult::Unshown }),
			Self::Edit => post(Message::Edit(id, -1)),
			#[cfg(feature = "camera")]
			Self::Camera(callbacks) => {
				for done in callbacks {
					done(false);
				}
			},
		}
	}
}

struct Services {
	dispatch: Option<Dispatch>,
	pending:  Vec<(DialogId, Pending)>,
}

static SERVICES: Mutex<Services> = Mutex::new(Services { dispatch: None, pending: Vec::new() });

impl Services {
	fn take(&mut self, id: DialogId, accepts: impl FnOnce(&Pending) -> bool) -> Option<Pending> {
		let index = self.pending.iter().position(|(key, _)| *key == id)?;
		if !accepts(&self.pending[index].1) {
			return None;
		}
		Some(self.pending.swap_remove(index).1)
	}

	fn send(&self, op: &str, args: &[&str]) -> Result<(), HostError> {
		let dispatch = self.dispatch.ok_or(HostError::Unsupported)?;
		let string = |s: &str| CString::new(s).map_err(|err| HostError::Failed(err.to_string()));
		let op = string(op)?;
		let args = args
			.iter()
			.map(|arg| string(arg))
			.collect::<Result<Vec<_>, _>>()?;
		let ptrs = args.iter().map(|s| s.as_ptr()).collect::<Vec<_>>();
		if dispatch(op.as_ptr(), ptrs.as_ptr(), ptrs.len()) {
			Ok(())
		} else {
			Err(HostError::Failed("UIAbility unavailable".into()))
		}
	}
}

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_bind(dispatch: Option<Dispatch>) {
	let previous = {
		let mut services = SERVICES.lock();
		services.dispatch = dispatch;
		std::mem::take(&mut services.pending)
	};
	for (id, pending) in previous {
		pending.cancel(id);
	}
}

pub(super) fn request(op: &str, args: &[&str]) -> Result<(), HostError> {
	let pending = match op {
		"pick" => Pending::Pick,
		"message" => Pending::Message(args.len().saturating_sub(4).max(1)),
		"edit" => Pending::Edit,
		_ => return SERVICES.lock().send(op, args),
	};
	let id = args
		.first()
		.and_then(|s| s.parse().ok())
		.map(DialogId)
		.ok_or_else(|| HostError::Failed("missing dialog id".into()))?;
	// The nonblocking enqueue and registration must be atomic with respect to
	// stop and replies.
	let mut services = SERVICES.lock();
	let previous = services
		.pending
		.iter()
		.position(|(_, old)| {
			matches!(
				(&pending, old),
				(Pending::Pick, Pending::Pick | Pending::Reading) | (Pending::Edit, Pending::Edit)
			)
		})
		.map(|i| services.pending.swap_remove(i));
	let sent = services.send(op, args);
	if sent.is_ok() {
		services.pending.push((id, pending));
	}
	drop(services);
	if let Some((id, previous)) = previous {
		previous.cancel(id);
	}
	sent
}

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_pending(id: u64) -> bool {
	SERVICES.lock().pending.iter().any(|(key, _)| key.0 == id)
}

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_cancel(id: u64) {
	let id = DialogId(id);
	let pending = SERVICES.lock().take(id, |p| !matches!(p, Pending::Reading));
	if let Some(pending) = pending {
		pending.cancel(id);
	}
}

pub(super) fn begin_read(id: DialogId) -> bool {
	let mut services = SERVICES.lock();
	let Some((_, pending @ Pending::Pick)) = services.pending.iter_mut().find(|(key, _)| *key == id)
	else {
		return false;
	};
	*pending = Pending::Reading;
	true
}

pub(super) fn finish_read(id: DialogId) -> bool {
	SERVICES
		.lock()
		.take(id, |p| matches!(p, Pending::Reading))
		.is_some()
}

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_answer(id: u64, index: i32) {
	let id = DialogId(id);
	let Some(Pending::Message(count)) = SERVICES
		.lock()
		.take(id, |p| matches!(p, Pending::Message(_)))
	else {
		return;
	};
	let result = match usize::try_from(index) {
		Ok(button) if button < count => DialogResult::Message { button, checked: false },
		_ => DialogResult::Unshown,
	};
	send_event(Event::Dialog { id, result });
}

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_edit(id: u64, index: i32) {
	let id = DialogId(id);
	if SERVICES
		.lock()
		.take(id, |p| matches!(p, Pending::Edit))
		.is_some()
	{
		post(Message::Edit(id, index));
	}
}

#[cfg(feature = "camera")]
pub(super) fn ask_camera(reply: Permission) {
	let mut services = SERVICES.lock();
	if let Some((_, Pending::Camera(callbacks))) = services
		.pending
		.iter_mut()
		.find(|(_, p)| matches!(p, Pending::Camera(_)))
	{
		callbacks.push(reply);
		return;
	}
	let id = DialogId::next();
	if services.send("camera", &[&id.0.to_string()]).is_ok() {
		services.pending.push((id, Pending::Camera(vec![reply])));
	} else {
		drop(services);
		reply(false);
	}
}

#[cfg(feature = "camera")]
#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_camera_reply(id: u64, granted: bool) {
	let pending = SERVICES
		.lock()
		.take(DialogId(id), |p| matches!(p, Pending::Camera(_)));
	if let Some(Pending::Camera(callbacks)) = pending {
		for done in callbacks {
			done(granted);
		}
	}
}

#[cfg(feature = "notifications")]
#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_clicked(id: *const c_char) {
	// SAFETY: the bridge lends a terminated notification id for this call.
	let id = unsafe { std::ffi::CStr::from_ptr(id) }
		.to_string_lossy()
		.into_owned();
	send_event(Event::NotificationClicked { id, action: None });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_open_url(url: *const c_char) {
	// SAFETY: the NAPI bridge lends a NUL-terminated UTF-8 URI for this call.
	let url = unsafe { std::ffi::CStr::from_ptr(url) };
	if let Ok(url) = url.to_str() {
		send_event(Event::OpenUrl(url.to_owned()));
	}
}
