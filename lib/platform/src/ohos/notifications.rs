use crate::{HostError, Notification};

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
			if notification.silent { "1" } else { "0" },
		])
	}

	/// Removes a local notification, including one posted before a restart.
	pub fn remove_notification(&mut self, id: &str) {
		if super::services::request("notifyRemove", &[&label(id)]).is_err() {
			tracing::warn!("could not queue notification removal");
		}
	}

	/// Asks the user to allow notifications while the app is in the foreground.
	pub fn request_notification_permission(&mut self) {
		if super::services::request("notifyPermission", &[]).is_err() {
			tracing::warn!("could not queue notification permission request");
		}
	}
}
