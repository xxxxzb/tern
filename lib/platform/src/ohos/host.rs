use std::{ffi::c_void, path::Path, ptr::NonNull};

use super::{
	OwnedWindow, Proxy, clipboard,
	geometry::Geometry,
	gesture::{Fingers, Touch},
	ime::Ime,
	send_event,
};
use crate::{
	App, AppPhase, ClipboardData, Contents, DialogId, DialogResult, Display, EditCommand, Event,
	FrameGate, FrameTime, HapticCapability, HapticFeedback, HapticOutcome, HostError, KeepAwake,
	Menu, MessageBox, PointerType, Rect, SaveDialog, Size, TextInput, Vec2, menu,
};

/// Window and input state owned by the native event loop.
#[derive(Default)]
pub struct Host {
	pub(super) window:    Option<OwnedWindow>,
	pub(super) geometry:  Geometry,
	pub(super) gate:      FrameGate,
	pub(super) frame:     bool,
	pub(super) due:       Option<f64>,
	pub(super) active:    bool,
	pub(super) period:    f64,
	pub(super) dark:      bool,
	pub(super) menu:      Vec<menu::Entry>,
	pub(super) editing:   bool,
	pub(super) ime:       Ime,
	fingers:              Fingers,
	contacts:             Vec<usize>,
	event_time:           Option<f64>,
	presented:            bool,
	pub(super) selection: Option<(DialogId, u64, Vec<EditCommand>)>,
}

impl Host {
	pub(super) fn owns(&self, id: usize) -> bool {
		self
			.window
			.as_ref()
			.is_some_and(|w| w.0.as_ptr().addr() == id)
	}

	pub(super) fn detach(&mut self, app: &mut impl App) {
		self.selection = None;
		self.ime.set_focused(false);
		self.cancel_touches(app);
	}

	/// The retained XComponent window while its surface is attached.
	pub fn native_window(&self) -> NonNull<c_void> {
		self.window.as_ref().expect("surface attached").0
	}

	/// Whether the foreground app has a nonempty drawable area.
	pub fn can_present(&self) -> bool {
		self.active && self.window.is_some() && !self.content_rect()[2..].contains(&0)
	}

	/// The entire surface in physical pixels.
	pub fn surface_size(&self) -> [u32; 2] {
		self.geometry.pixels
	}

	/// Left, top, width and height available for drawing in surface pixels.
	pub fn content_rect(&self) -> [u32; 4] {
		self.geometry.content()
	}

	/// Physical pixels per logical point, including the system font scale.
	pub fn scale(&self) -> f64 {
		self.geometry.scale
	}

	/// Logical content size after subtracting safe areas and the keyboard.
	pub fn size(&self) -> Size {
		let [_, _, width, height] = self.content_rect();
		Size::new((f64::from(width) / self.scale()) as f32, (f64::from(height) / self.scale()) as f32)
	}

	/// The active window as a single logical display.
	pub fn displays(&self) -> Vec<Display> {
		let frame = Rect::from_origin_size(Vec2::ZERO, self.size());
		vec![Display { frame, work_area: frame, scale: self.scale(), primary: true }]
	}

	/// Monotonic seconds on the native VSync clock.
	pub fn now(&self) -> f64 {
		let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
		// SAFETY: time is writable for the duration of this call.
		unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut time) };
		time.tv_sec as f64 + time.tv_nsec as f64 / 1e9
	}

	/// Time of the touch currently being dispatched.
	pub fn event_time(&self) -> Option<f64> {
		self.event_time
	}

	/// The current display rate, or 60 Hz before the first VSync.
	pub fn refresh_hz(&self) -> f64 {
		self.period.recip()
	}

	/// A thread-safe handle to this event loop.
	pub const fn proxy(&self) -> Proxy {
		Proxy
	}

	/// Schedules the next display tick.
	pub fn request_frame(&mut self) {
		self.frame = true;
	}

	/// Keeps a frame pending while the window is hidden.
	pub fn request_frame_when_presentable(&mut self) {
		self.request_frame();
	}

	/// Caps drawing without changing the display rate.
	pub fn set_frame_limit(&mut self, hz: Option<f64>) {
		self.gate.set_limit(hz);
	}

	/// Schedules a redraw unless an earlier deadline is pending.
	pub fn request_frame_after(&mut self, seconds: f64) {
		if !(seconds.is_finite() && seconds > 0.0) {
			self.request_frame();
			return;
		}
		let due = self.now() + seconds;
		self.due = Some(self.due.map_or(due, |current| current.min(due)));
	}

	/// Reports the first successful swap and retries missed frames.
	pub fn startup_frame(&mut self, presented: bool) {
		if !self.presented {
			if presented {
				self.presented = true;
				tracing::info!("first frame presented");
				let _ = super::services::request("presented", &[]);
			} else {
				self.request_frame();
			}
		}
	}

	pub(super) fn phase(&self) -> AppPhase {
		if self.active {
			AppPhase::Active
		} else {
			AppPhase::Background
		}
	}

	pub(super) fn draw(&mut self, app: &mut impl App, target: f64) {
		self.frame = false;
		self.gate.ran(target);
		let now = self.now();
		app.frame(self, FrameTime { now, target });
	}

	pub(super) fn touch(&mut self, app: &mut impl App, action: i32, touches: &[Touch]) {
		let touch = touches[0];
		let id = touch.key;
		let events = match action {
			0 if !self.contacts.contains(&id) => {
				self.contacts.push(id);
				self.fingers.down(touch)
			},
			1 => {
				self.contacts.retain(|key| *key != id);
				self.fingers.up(&touch)
			},
			2 => self
				.fingers
				.moved(touches)
				.into_iter()
				.map(|(event, _)| event)
				.collect(),
			3 => return self.cancel_touches(app),
			_ => return,
		};
		self.event_time = Some(touch.time);
		for event in events {
			app.event(self, event);
		}
		self.event_time = None;
	}

	pub(super) fn cancel_touches(&mut self, app: &mut impl App) {
		while let Some(id) = self.contacts.pop() {
			for event in self.fingers.cancel(id) {
				app.event(self, event);
			}
		}
	}

	/// Sends individual pointers instead of interpreting two-finger gestures.
	pub fn set_raw_touches(&mut self, raw: bool) {
		self.fingers.set_raw(raw);
	}

	/// Whether the ability uses the dark color mode.
	pub fn dark_appearance(&self) -> bool {
		self.dark
	}

	/// Synchronizes the IME with the focused editor.
	pub fn set_text_input(&mut self, input: Option<&TextInput>) {
		self.editing = input.is_some();
		let [x, y, ..] = self.content_rect();
		let [left, top] = self.geometry.origin;
		self.ime.set_text_input(input, self.scale(), [
			left.saturating_add_unsigned(x),
			top.saturating_add_unsigned(y),
		]);
	}

	/// Requests the keyboard after a tap in an editor.
	pub fn tapped(&mut self, kind: PointerType) {
		self.ime.tapped(kind);
	}

	/// The native IME reads surrounding text from the focused field.
	pub const fn reads_text_fields(&self) -> bool {
		true
	}

	/// Switches between composed and raw input.
	pub fn set_ime(&mut self, on: bool) {
		self.ime.set_ime(on);
	}

	/// Detaches the current editor to discard its marked text.
	pub fn end_composition(&mut self) {
		self.ime.end_composition();
	}

	/// Presents the enabled edit actions for the current selection.
	pub fn show_edit_menu(&mut self, menu: &crate::EditMenu) {
		use stencil_i18n::tr;
		let id = DialogId::next();
		let mut commands = Vec::new();
		let mut args = vec![id.0.to_string()];
		for (enabled, command, label) in [
			(menu.cut, EditCommand::Cut, tr!("menu.cut")),
			(menu.copy, EditCommand::Copy, tr!("menu.copy")),
			(menu.paste, EditCommand::Paste, tr!("menu.paste")),
			(menu.select_all, EditCommand::SelectAll, tr!("menu.select_all")),
		] {
			if enabled {
				commands.push(command);
				args.push(label.replace('&', ""));
				args.push(
					if command == EditCommand::Paste {
						"paste"
					} else {
						"edit"
					}
					.into(),
				);
			}
		}
		self.selection = None;
		if !commands.is_empty() {
			let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
			match super::services::request("edit", &refs) {
				Ok(()) => self.selection = Some((id, self.ime.selection_version(), commands)),
				Err(error) => tracing::warn!(%error, "cannot show edit menu"),
			}
		}
	}

	/// The platform has no magnifier for a custom editor.
	pub const fn show_loupe(&mut self, _at: Option<Vec2>) {}

	/// The renderer fills the entire drawable area.
	pub const fn set_background(&mut self, _color: stencil_color::Rgba) {}

	/// Plain text from the system pasteboard when access is granted.
	pub fn clipboard_text(&self) -> Option<String> {
		self.clipboard().text
	}

	/// Writes plain text to the system pasteboard.
	pub fn set_clipboard_text(&mut self, text: &str) {
		self.set_clipboard(&ClipboardData { text: Some(text.into()), ..Default::default() });
	}

	/// Reads supported text and HTML representations.
	pub fn clipboard(&self) -> ClipboardData {
		clipboard::read()
	}

	/// Reads the pasteboard without decoding images.
	pub fn clipboard_undecoded(&self) -> ClipboardData {
		self.clipboard()
	}

	/// Lists pasteboard types supported for reading.
	pub fn clipboard_types(&self) -> Vec<String> {
		clipboard::types()
	}

	/// Reads the requested pasteboard representations.
	pub fn clipboard_flavors(&self, types: &[&str]) -> Vec<(String, Vec<u8>)> {
		clipboard::flavors(types)
	}

	/// Writes the supported representations to the pasteboard.
	pub fn set_clipboard(&mut self, data: &ClipboardData) {
		clipboard::write(data);
	}

	/// Installs accelerators for an external keyboard.
	pub fn set_menu(&mut self, menu: Option<&Menu>) {
		self.menu = menu
			.map_or_default(|m| menu::resolve(m, menu::Target::Linux, &crate::app_identity().name));
	}

	/// Closes unsupported native popups without choosing an item.
	pub fn popup_menu(&mut self, _menu: &Menu, _at: Vec2) {
		self.end_drawn_menu(None);
	}

	/// Native popups are unavailable.
	pub const fn close_popup_menu(&mut self) {}

	/// Dispatches a selection from a menu drawn by the app.
	pub fn end_drawn_menu(&mut self, chosen: Option<menu::Command>) {
		if let Some(event) = chosen.and_then(super::keys::command) {
			send_event(event);
		}
		send_event(Event::MenuClosed);
	}

	fn answer(&self, result: DialogResult) -> DialogId {
		let id = DialogId::next();
		send_event(Event::Dialog { id, result });
		id
	}

	/// Cancels native save requests until export is supported.
	pub fn save_dialog(&mut self, _dialog: &SaveDialog) -> DialogId {
		tracing::warn!("save dialog unavailable");
		self.answer(DialogResult::Save(None))
	}

	/// Reports that writing through a native save picker is unavailable.
	pub fn save_file(&mut self, _dialog: &SaveDialog, _contents: Contents) -> DialogId {
		self.answer(DialogResult::Written(Err(HostError::Unsupported.to_string())))
	}

	/// Shows a system dialog with up to three choices.
	pub fn message_box(&mut self, message: &MessageBox) -> DialogId {
		if message.checkbox.is_some() || message.buttons.len() > 3 {
			return self.answer(DialogResult::Unshown);
		}
		let id = DialogId::next();
		let number = id.0.to_string();
		let cancel = message
			.cancel
			.map_or_else(|| "-1".into(), |n| n.to_string());
		let mut args = vec![
			number.as_str(),
			&cancel,
			message.message.as_str(),
			message.detail.as_deref().unwrap_or(""),
		];
		args.extend(message.buttons.iter().map(String::as_str));
		if super::services::request("message", &args).is_err() {
			send_event(Event::Dialog { id, result: DialogResult::Unshown });
		}
		id
	}

	/// Asks the ability to open an HTTP or HTTPS link.
	pub fn open_url(&mut self, url: &str) -> Result<(), HostError> {
		if !url.starts_with("https://") && !url.starts_with("http://") {
			return Err(HostError::Unsupported);
		}
		super::services::request("link", &[url])
	}

	/// Opening sandbox paths in other apps is unsupported.
	pub const fn open_path(&mut self, _path: &Path) -> Result<(), HostError> {
		Err(HostError::Unsupported)
	}

	/// The system file manager cannot reveal sandbox paths.
	pub const fn reveal_path(&mut self, _path: &Path) -> Result<(), HostError> {
		Err(HostError::Unsupported)
	}

	/// There is no trash for sandbox files.
	pub const fn trash_path(&mut self, _path: &Path) -> Result<(), HostError> {
		Err(HostError::Unsupported)
	}

	#[cfg(feature = "share")]
	/// Native sharing is unavailable.
	pub const fn share(&mut self, _data: &crate::ShareData, _anchor: Rect) -> Result<(), HostError> {
		Err(HostError::Unsupported)
	}

	/// ArkTS checks the selected preset on the device when playing it.
	pub const fn haptic_capability(&self) -> HapticCapability {
		HapticCapability::Unverified
	}

	/// Submits a single touch effect. The system may mute it.
	///
	/// # Errors
	/// Returns an error if the foreground ability cannot accept the request.
	pub fn haptic(&mut self, feedback: HapticFeedback) -> Result<HapticOutcome, HostError> {
		if !self.can_present() {
			return Err(HostError::Unsupported);
		}
		let effect = match feedback {
			HapticFeedback::Selection | HapticFeedback::ImpactLight | HapticFeedback::ImpactSoft => {
				"haptic.effect.soft"
			},
			HapticFeedback::ImpactMedium | HapticFeedback::ImpactHeavy => "haptic.effect.hard",
			HapticFeedback::ImpactRigid => "haptic.effect.sharp",
			HapticFeedback::Success => "haptic.notice.success",
			HapticFeedback::Warning => "haptic.notice.warning",
			HapticFeedback::Error => "haptic.notice.fail",
		};
		super::services::request("haptic", &[effect])?;
		Ok(HapticOutcome::Submitted)
	}

	/// Requests or releases the foreground window's screen wake lock.
	pub fn prevent_sleep(&mut self, keep: Option<KeepAwake>) {
		if let Err(error) =
			super::services::request("awake", &[if keep.is_some() { "1" } else { "0" }])
		{
			tracing::warn!(%error, "set screen wake lock");
		}
	}

	/// Touch devices have no persistent cursor position.
	pub const fn cursor_position(&self) -> Option<Vec2> {
		None
	}

	#[cfg(feature = "webview")]
	/// Reports that embedded pages cannot be inspected.
	pub fn inspect_webview(&mut self, _id: crate::WebViewId) -> Option<crate::WebInspector> {
		Some(crate::WebInspector::Unavailable(HostError::Unsupported.to_string()))
	}
}

#[cfg(feature = "notifications")]
impl Host {
	/// Reports that remote push registration is unsupported.
	pub fn register_push(&mut self) {
		send_event(Event::PushToken(Err(HostError::Unsupported.to_string())));
	}

	/// No push keys are retained without a push provider.
	pub const fn set_push_keys(&mut self, _: &[crate::PushKey]) {}

	/// Whether the system can show live updates.
	pub const fn live_activities(&self) -> bool {
		false
	}

	/// Reports that live updates are unavailable.
	pub const fn live_activity(
		&mut self,
		_: &crate::LiveActivity,
	) -> Result<(), crate::LiveActivityError> {
		Err(crate::LiveActivityError::Unsupported)
	}

	/// There are no ongoing live updates.
	pub const fn end_live_activity(&mut self, _: &str, _: Option<&str>, _: crate::LiveActivityEnd) {}
}
