use std::{
	ffi::{CStr, c_char, c_void},
	sync::LazyLock,
};

use accesskit::{Action, ActionRequest, Toggled, TreeUpdate};
use parking_lot::Mutex;

use super::{CLEAR, GAIN, Geometry, Info, Provider, SET_TEXT};
use crate::ohos::{Host, Message, post, services};

static PROVIDER: LazyLock<Mutex<Provider>> = LazyLock::new(Mutex::default);

fn current<T>(instance: u64, f: impl FnOnce(&mut Provider) -> T) -> Option<T> {
	let mut provider = PROVIDER.lock();
	(instance != 0 && provider.instance == instance).then(|| f(&mut provider))
}

fn notify(instance: u64, id: i32, event: &str) {
	let _ = services::request("a11y", &[&instance.to_string(), &id.to_string(), event]);
}

pub(in crate::ohos) fn performed(instance: u64, id: i32, action: Action) {
	let event = match action {
		Action::Click => "click",
		Action::ShowContextMenu => "long",
		Action::ScrollUp | Action::ScrollDown | Action::ScrollLeft | Action::ScrollRight => "scroll",
		_ => return,
	};
	notify(instance, id, event);
}

impl Host {
	/// Whether the foreground XComponent has an active accessibility client.
	pub fn accessibility_active(&self) -> bool {
		self.a11y != 0 && self.can_present()
	}

	/// Consume the document's full activation or incremental AccessKit update.
	pub fn update_accessibility(&mut self, update: TreeUpdate) {
		if let Some(events) = current(self.a11y, |p| {
			p.view = self.geometry;
			p.update(update)
		}) {
			for (id, event) in events {
				notify(self.a11y, id, event);
			}
		}
	}
}

pub(in crate::ohos) fn geometry(instance: u64, view: Geometry) {
	current(instance, |p| p.view = view);
}

pub(in crate::ohos) fn accepts(instance: u64, id: i32, request: &ActionRequest) -> bool {
	PROVIDER.lock().accepts(instance, id, request)
}

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_a11y_activate(instance: u64) {
	PROVIDER.lock().switch(instance);
	post(Message::Accessibility(instance));
}

#[repr(C)]
struct Element {
	id:        i32,
	parent:    i32,
	rect:      [i32; 4],
	actions:   i32,
	anchor:    i32,
	cursor:    i32,
	enabled:   bool,
	focused:   bool,
	reader:    bool,
	editable:  bool,
	password:  bool,
	selected:  bool,
	checkable: bool,
	checked:   bool,
	component: *const c_char,
	label:     *const c_char,
	value:     *const c_char,
	hint:      *const c_char,
	children:  *mut i64,
	count:     i32,
}

impl Info {
	fn element(&mut self) -> Element {
		let [anchor, cursor] = self.selection.unwrap_or([-1, -1]);
		Element {
			id: self.id,
			parent: self.parent,
			rect: self.rect,
			actions: self.actions,
			anchor,
			cursor,
			enabled: self.enabled,
			focused: self.focused,
			reader: self.reader,
			editable: self.editable,
			password: self.password,
			selected: self.selected,
			checkable: self.toggled.is_some(),
			checked: self.toggled == Some(Toggled::True),
			component: self.component.as_ptr(),
			label: self.label.as_ptr(),
			value: self.value.as_ptr(),
			hint: self.hint.as_ptr(),
			children: self.children.as_mut_ptr(),
			count: self.children.len() as i32,
		}
	}
}

type Append = extern "C" fn(*mut c_void, *const Element) -> bool;

#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_a11y_query(
	instance: u64,
	id: i64,
	kind: i32,
	param: i32,
	text: *const c_char,
	context: *mut c_void,
	append: Option<Append>,
) -> bool {
	let Some(append) = append else { return false };
	let text = if text.is_null() {
		""
	} else {
		// SAFETY: ArkUI lends a terminated query string for this callback.
		let Ok(text) = unsafe { CStr::from_ptr(text) }.to_str() else {
			return false;
		};
		text
	};
	let Some(Some(mut nodes)) = current(instance, |p| p.query(id, kind, param, text)) else {
		return false;
	};
	nodes
		.iter_mut()
		.all(|node| append(context, &node.element()))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_a11y_action(
	instance: u64,
	id: i64,
	op: i32,
	text: *const c_char,
	anchor: i32,
	focus: i32,
) -> bool {
	if matches!(op, GAIN | CLEAR) {
		if let Some(Some(target)) = current(instance, |p| p.focus(id, op == GAIN)) {
			notify(instance, target, if op == GAIN { "focus" } else { "clear" });
			return true;
		}
		return false;
	}
	let text = if op == SET_TEXT && !text.is_null() {
		// SAFETY: The action owns this terminated string until this function
		// returns.
		unsafe { CStr::from_ptr(text) }.to_str().ok()
	} else {
		None
	};
	let Some(Some(request)) = current(instance, |p| p.request(id, op, text, anchor, focus)) else {
		return false;
	};
	post(Message::Assist(instance, id as i32, request));
	true
}
