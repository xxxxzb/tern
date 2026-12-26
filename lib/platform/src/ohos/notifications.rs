use std::ffi::{CStr, c_char};

use crate::{
	Event, HostError, LiveActivity, LiveActivityEnd, LiveActivityError, Notification, PushKey,
	PushService, PushToken,
};

const LIVE_EVENT: Option<&str> = option_env!("STENCIL_OHOS_LIVE_EVENT");

#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_push_token(token: *const c_char) {
	let result = if token.is_null() {
		Err(HostError::Unsupported.to_string())
	} else {
		// SAFETY: the NAPI callback lends a terminated UTF-8 token for this call.
		unsafe { CStr::from_ptr(token) }
			.to_str()
			.ok()
			.filter(|t| !t.is_empty() && !t.contains(char::is_whitespace))
			.map(|token| PushToken { service: PushService::Huawei, token: token.to_owned() })
			.ok_or_else(|| HostError::Unsupported.to_string())
	};
	super::send_event(Event::PushToken(result));
}

fn label(id: &str) -> String {
	format!("{:016x}", stencil_hash::stable_hash(id.as_bytes()))
}

impl super::Host {
	/// Queues a local notification. A tap opens the app, where the user can
	/// answer any approval. The notification itself has no action buttons.
	///
	/// # Errors
	/// Returns the bridge error if the request cannot be queued.
	pub fn notify(&mut self, notification: &Notification) -> Result<(), HostError> {
		let id = &notification.id;
		super::services::request("notify", &[
			&label(id),
			id,
			&notification.title,
			notification.subtitle.as_deref().unwrap_or_default(),
			&notification.body,
			if notification.silent || notification.channel.as_ref().is_some_and(|c| !c.urgent) {
				"1"
			} else {
				"0"
			},
			notification.group.as_deref().unwrap_or_default(),
		])
	}

	/// Removes a local notification, including one posted before a restart.
	pub fn remove_notification(&mut self, id: &str) {
		if super::services::request("notifyRemove", &[&label(id), id]).is_err() {
			tracing::warn!("could not queue notification removal");
		}
	}

	/// Asks the user to allow notifications while the app is in the foreground.
	pub fn request_notification_permission(&mut self) {
		if super::services::request("notifyPermission", &[]).is_err() {
			tracing::warn!("could not queue notification permission request");
		}
	}

	/// Requests the current Push Kit token and listens for rotations.
	pub fn register_push(&mut self) {
		if let Err(error) = super::services::request("notifyRegister", &[]) {
			super::send_event(Event::PushToken(Err(error.to_string())));
		}
	}

	/// Push Kit shows anonymous system alerts. No key leaves the app.
	pub fn set_push_keys(&mut self, keys: &[PushKey]) {
		let grants: Vec<_> = keys.iter().map(|key| key.grant.as_str()).collect();
		if let Err(error) = super::services::request("notifyGrants", &grants) {
			tracing::warn!(%error, "cannot refresh push grant ids");
		}
	}

	/// Only builds with an approved Live View event offer this setting.
	pub const fn live_activities(&self) -> bool {
		matches!(LIVE_EVENT, Some(event) if !event.is_empty())
	}

	/// Queues a local live view with a bounded lifetime.
	///
	/// # Errors
	/// Returns an error if live views are unavailable or the bridge is closed.
	pub fn live_activity(&mut self, activity: &LiveActivity) -> Result<(), LiveActivityError> {
		let event = LIVE_EVENT
			.filter(|event| !event.is_empty())
			.ok_or(LiveActivityError::Unsupported)?;
		super::services::request("notifyLive", &[
			&label(&activity.id),
			event,
			&activity.state,
			&activity.stale_s.to_string(),
			if activity.alert { "1" } else { "0" },
		])
		.map_err(|_| LiveActivityError::System)
	}

	/// Stops the local view, optionally keeping its last state in the
	/// notification panel.
	pub fn end_live_activity(&mut self, id: &str, state: Option<&str>, end: LiveActivityEnd) {
		if !self.live_activities() {
			return;
		}
		let keep = match end {
			LiveActivityEnd::Now => 0,
			LiveActivityEnd::After(seconds) => seconds.min(3600),
		};
		if let Err(error) = super::services::request("notifyEnd", &[
			&label(id),
			state.unwrap_or_default(),
			&keep.to_string(),
		]) {
			tracing::warn!(%error, "cannot end live view");
		}
	}
}
