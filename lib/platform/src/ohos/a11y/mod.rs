//! ArkUI queries are synchronous. Only the AccessKit consumer and its visible
//! index are shared. No native calls or event delivery while holding the lock.
#[cfg(target_env = "ohos")]
mod bridge;
#[cfg(target_env = "ohos")]
pub(super) use bridge::{accepts, geometry, performed};
#[cfg(test)]
mod tests;

use std::ffi::{CStr, CString};

use accesskit::{
	Action, ActionData, ActionRequest, AriaCurrent, Rect, Role, TextSelection, Toggled, TreeUpdate,
};
use accesskit_consumer::{FullNodeId, NodeRef, Tree, TreeChangeHandler};
use stencil_hash::HashMap;

#[cfg(target_env = "ohos")]
use super::geometry::Geometry;
#[cfg(not(target_env = "ohos"))]
use crate::ohos_geometry::Geometry;

const CLICK: i32 = 0x10;
const LONG_CLICK: i32 = 0x20;
const GAIN: i32 = 0x40;
const CLEAR: i32 = 0x80;
const FORWARD: i32 = 0x100;
const BACKWARD: i32 = 0x200;
const SELECT: i32 = 0x2000;
const SET_TEXT: i32 = 0x4000;
const CURSOR: i32 = 0x100000;

#[derive(Default)]
struct Provider {
	instance: u64,
	view:     Geometry,
	tree:     Option<Tree>,
	rows:     Vec<Row>,
	focus:    Option<i32>,
	next:     i32,
}

struct Row {
	key:       FullNodeId,
	id:        i32,
	parent:    i32,
	end:       usize,
	rect:      Rect,
	focusable: bool,
}

struct Info {
	id:        i32,
	parent:    i32,
	children:  Vec<i64>,
	rect:      [i32; 4],
	component: &'static CStr,
	label:     CString,
	value:     CString,
	hint:      CString,
	actions:   i32,
	selection: Option<[i32; 2]>,
	enabled:   bool,
	focused:   bool,
	reader:    bool,
	editable:  bool,
	password:  bool,
	selected:  bool,
	toggled:   Option<Toggled>,
}

fn component(n: NodeRef) -> &'static CStr {
	match n.role() {
		Role::Window => c"Root",
		Role::Button | Role::MenuItem => c"Button",
		Role::Link => c"Hyperlink",
		Role::CheckBox | Role::MenuItemCheckBox => c"Checkbox",
		Role::Switch => c"Toggle",
		Role::RadioButton | Role::MenuItemRadio => c"Radio",
		Role::List | Role::ListBox => c"List",
		Role::ListItem | Role::ListBoxOption | Role::Tab => c"ListItem",
		Role::ScrollView => c"Scroll",
		Role::Image => c"Image",
		Role::MultilineTextInput => c"TextArea",
		_ if n.is_text_input() => c"TextInput",
		_ if n.data().supports_action(Action::Click) => c"Button",
		_ => c"Text",
	}
}

fn actions(n: NodeRef) -> i32 {
	if n.is_disabled() {
		return 0;
	}
	let has = |action| n.data().supports_action(action);
	let mut mask = 0;
	if has(Action::Click) || (n.is_text_input() && has(Action::Focus)) {
		mask |= CLICK;
	}
	if has(Action::ShowContextMenu)
		&& !n.is_password_input()
		&& (mask != 0 || n.data().label().is_some())
	{
		mask |= LONG_CLICK;
	}
	if has(Action::ScrollDown) || has(Action::ScrollRight) {
		mask |= FORWARD;
	}
	if has(Action::ScrollUp) || has(Action::ScrollLeft) {
		mask |= BACKWARD;
	}
	if n.is_text_input() && !n.is_password_input() {
		if !n.is_read_only() && has(Action::SetValue) {
			mask |= SET_TEXT;
		}
		if has(Action::SetTextSelection) && n.supports_text_ranges() {
			mask |= SELECT | CURSOR;
		}
	}
	mask
}

fn screen(rect: Rect, view: Geometry) -> [i32; 4] {
	let [x, y, ..] = view.content();
	let left = f64::from(view.origin[0]) + f64::from(x);
	let top = f64::from(view.origin[1]) + f64::from(y);
	[
		(left + rect.x0 * view.scale).floor() as i32,
		(top + rect.y0 * view.scale).floor() as i32,
		(left + rect.x1 * view.scale).ceil() as i32,
		(top + rect.y1 * view.scale).ceil() as i32,
	]
}

fn selection(n: NodeRef) -> Option<[i32; 2]> {
	if !n.is_text_input() || n.is_password_input() || !n.supports_text_ranges() {
		return None;
	}
	n.text_selection_anchor()
		.zip(n.text_selection_focus())
		.map(|(a, b)| [a.to_global_utf16_index() as i32, b.to_global_utf16_index() as i32])
}

fn selected(n: NodeRef) -> bool {
	n.is_selected().unwrap_or(false) || n.aria_current().is_some_and(|c| c != AriaCurrent::False)
}

struct Ids {
	visible: HashMap<FullNodeId, (i32, Option<&'static str>)>,
	reader:  Option<i32>,
}

impl TreeChangeHandler for Ids {
	fn node_added(&mut self, _: &NodeRef) {}

	fn focus_moved(&mut self, _: Option<&NodeRef>, _: Option<&NodeRef>) {}

	fn node_removed(&mut self, node: &NodeRef) {
		self.visible.remove(&node.id());
	}

	fn node_updated(&mut self, old: &NodeRef, new: &NodeRef) {
		if old.role() != new.role()
			|| old.is_disabled() != new.is_disabled()
			|| (old.data().supports_action(Action::Click) && old.data().label() != new.data().label())
		{
			self.visible.remove(&old.id());
			return;
		}
		let Some((id, event)) = self.visible.get_mut(&new.id()) else {
			return;
		};
		if new.is_password_input() || new.is_root() {
			return;
		}
		let focused = new.is_focused() || self.reader == Some(*id);
		if ((new.is_text_input() || focused) && old.raw_value() != new.raw_value())
			|| (focused && old.data().label() != new.data().label())
		{
			*event = Some("text");
		} else if selection(*old) != selection(*new)
			|| selected(*old) != selected(*new)
			|| old.toggled() != new.toggled()
		{
			*event = Some("selected");
		}
	}
}

impl Provider {
	fn switch(&mut self, instance: u64) {
		self.instance = instance;
		self.tree = None;
		self.rows.clear();
		self.focus = None;
	}

	fn update(&mut self, update: TreeUpdate) -> Vec<(i32, &'static str)> {
		let mut events = Vec::new();
		let mut ids = Ids {
			visible: self.rows.iter().map(|r| (r.key, (r.id, None))).collect(),
			reader:  self.focus,
		};
		if let Some(tree) = &mut self.tree
			&& update.tree.is_none()
		{
			tree.update_and_process_changes(update, &mut ids);
		} else if update.tree.is_some() {
			ids.visible.clear();
			self.tree = Some(Tree::new(update, true));
		} else {
			return events;
		}
		let root = self.tree.as_ref().unwrap().state().root();
		let mut rows = Vec::with_capacity(self.rows.len());
		let mut stack = vec![(root, -1, root.bounding_box().unwrap_or_default())];
		while let Some((n, parent, clip)) = stack.pop() {
			if n.is_hidden() || n.role() == Role::TextRun || clip.is_empty() {
				continue;
			}
			let rect = n.bounding_box().unwrap_or_default().intersect(clip);
			let mut owner = parent;
			if !rect.is_empty() {
				let id = if n.is_root() {
					0
				} else if let Some(&(id, event)) = ids.visible.get(&n.id()) {
					if let Some(event) = event {
						events.push((id, event));
					}
					id
				} else {
					let Some(id) = self.next.checked_add(1) else {
						continue;
					};
					self.next = id;
					id
				};
				let focusable = !n.is_root()
					&& (n.data().label().is_some()
						|| n.raw_value().is_some()
						|| n.is_text_input()
						|| actions(n) != 0);
				rows.push(Row { key: n.id(), id, parent, end: 0, rect, focusable });
				owner = id;
			}
			if !n.is_password_input() {
				let child_clip = if n.clips_children() { rect } else { clip };
				stack.extend(n.children().rev().map(|child| (child, owner, child_clip)));
			}
		}
		let mut open: Vec<usize> = Vec::new();
		for i in 0..rows.len() {
			while let Some(&j) = open.last()
				&& rows[j].id != rows[i].parent
			{
				rows[j].end = i;
				open.pop();
			}
			open.push(i);
		}
		for i in open {
			rows[i].end = rows.len();
		}
		self.focus = self
			.focus
			.filter(|&id| rows.iter().any(|r| r.id == id && r.focusable));
		let changed = self
			.rows
			.iter()
			.map(|r| (r.id, r.parent))
			.ne(rows.iter().map(|r| (r.id, r.parent)));
		self.rows = rows;
		if changed {
			events.insert(0, (0, "content"));
		}
		events
	}

	fn accepts(&self, instance: u64, id: i32, request: &ActionRequest) -> bool {
		if instance == 0 || self.instance != instance {
			return false;
		}
		self.index(i64::from(id)).is_some_and(|i| {
			let n = self.node(i);
			n.locate() == (request.target_node, request.target_tree)
				&& !n.is_disabled()
				&& (if request.action == Action::Click {
					actions(n) & CLICK != 0
				} else {
					n.data().supports_action(request.action)
				})
		})
	}

	fn index(&self, id: i64) -> Option<usize> {
		let id = if id == -1 { 0 } else { i32::try_from(id).ok()? };
		self.rows.iter().position(|r| r.id == id)
	}

	fn node(&self, i: usize) -> NodeRef<'_> {
		self
			.tree
			.as_ref()
			.unwrap()
			.state()
			.node_by_id(self.rows[i].key)
			.unwrap()
	}

	fn info(&self, i: usize) -> Info {
		let row = &self.rows[i];
		let n = self.node(i);
		let password = n.is_password_input();
		let visible = |s: Option<&str>| CString::new(s.unwrap_or_default()).unwrap_or_default();
		let reader = self.focus == Some(row.id);
		let mut actions = actions(n);
		if row.focusable {
			actions |= if reader { CLEAR } else { GAIN };
		}
		let mut children = Vec::new();
		let mut j = i + 1;
		while j < row.end {
			children.push(i64::from(self.rows[j].id));
			j = self.rows[j].end;
		}
		Info {
			id: row.id,
			parent: row.parent,
			children,
			rect: screen(row.rect, self.view),
			component: component(n),
			label: visible(n.data().label().filter(|&label| {
				!n.is_root()
					&& !(password && (Some(label) == n.placeholder() || Some(label) == n.raw_value()))
			})),
			value: visible(n.raw_value().filter(|_| !password)),
			hint: visible(n.placeholder().filter(|_| !password)),
			actions,
			selection: selection(n),
			enabled: !n.is_disabled(),
			focused: !n.is_root() && n.is_focused(),
			reader,
			editable: n.is_text_input() && !n.is_read_only_or_disabled(),
			password,
			selected: selected(n),
			toggled: n.toggled(),
		}
	}

	fn query(&self, id: i64, kind: i32, param: i32, text: &str) -> Option<Vec<Info>> {
		let i = self.index(id)?;
		let row = &self.rows[i];
		let info = |j| self.info(j);
		let mut result = Vec::new();
		match kind {
			0 if (0..16).contains(&param) => {
				result.push(info(i));
				let mut parent = row.parent;
				if param & 1 != 0 {
					for j in (0..i).rev() {
						if self.rows[j].id == parent {
							result.push(info(j));
							parent = self.rows[j].parent;
						}
					}
				}
				if param & 2 != 0 {
					result.extend(
						(0..self.rows.len())
							.filter(|&j| j != i && self.rows[j].parent == row.parent)
							.map(info),
					);
				}
				if param & 12 != 0 {
					result.extend(
						(i + 1..row.end)
							.filter(|&j| param & 8 != 0 || self.rows[j].parent == row.id)
							.map(info),
					);
				}
			},
			1 if !text.is_empty() => {
				result.extend((i..row.end).map(info).filter(|item| {
					[&item.label, &item.value, &item.hint]
						.iter()
						.any(|s| s.to_str().is_ok_and(|s| s.contains(text)))
				}));
			},
			2 => result.push(info((i..row.end).find(|&j| match param {
				1 => j != 0 && self.node(j).is_focused(),
				2 => self.focus == Some(self.rows[j].id),
				_ => false,
			})?)),
			3 => result.push(info(self.next_focus(i, param)?)),
			_ => return None,
		}
		Some(result)
	}

	fn next_focus(&self, i: usize, direction: i32) -> Option<usize> {
		let can_focus = |&j: &usize| self.rows[j].focusable;
		let center = |r: Rect| accesskit::Point::new((r.x0 + r.x1) * 0.5, (r.y0 + r.y1) * 0.5);
		let from = center(self.rows[i].rect);
		match direction {
			16 => (i + 1..self.rows.len()).find(can_focus),
			32 => (0..if i == 0 { self.rows.len() } else { i })
				.rev()
				.find(can_focus),
			_ => (0..self.rows.len())
				.filter(can_focus)
				.filter_map(|j| {
					let d = center(self.rows[j].rect) - from;
					let (along, across) = match direction {
						1 => (-d.y, d.x),
						2 => (d.y, d.x),
						4 => (-d.x, d.y),
						8 => (d.x, d.y),
						_ => return None,
					};
					(along > 0.).then_some((j, along * along + 4. * across * across))
				})
				.min_by(|a, b| a.1.total_cmp(&b.1))
				.map(|(j, _)| j),
		}
	}

	fn focus(&mut self, id: i64, gain: bool) -> Option<i32> {
		let target = if id == -1 && !gain {
			self.focus?
		} else {
			let row = &self.rows[self.index(id)?];
			if !row.focusable {
				return None;
			}
			row.id
		};
		if gain {
			self.focus = Some(target);
		} else if self.focus == Some(target) {
			self.focus = None;
		} else {
			return None;
		}
		Some(target)
	}

	fn request(
		&self,
		id: i64,
		op: i32,
		text: Option<&str>,
		anchor: i32,
		focus: i32,
	) -> Option<ActionRequest> {
		let n = self.node(self.index(id)?);
		if actions(n) & op == 0 {
			return None;
		}
		let (action, data) = match op {
			CLICK => (Action::Click, None),
			LONG_CLICK => (Action::ShowContextMenu, None),
			FORWARD => (
				if n.data().supports_action(Action::ScrollDown) {
					Action::ScrollDown
				} else {
					Action::ScrollRight
				},
				None,
			),
			BACKWARD => (
				if n.data().supports_action(Action::ScrollUp) {
					Action::ScrollUp
				} else {
					Action::ScrollLeft
				},
				None,
			),
			SET_TEXT => (Action::SetValue, Some(ActionData::Value(text?.into()))),
			SELECT | CURSOR => {
				let position = |index| {
					let index = usize::try_from(index).ok()?;
					let p = n.text_position_from_global_utf16_index(index)?;
					(p.to_global_utf16_index() == index).then(|| p.to_raw())
				};
				let selection = TextSelection { anchor: position(anchor)?, focus: position(focus)? };
				(Action::SetTextSelection, Some(ActionData::SetTextSelection(selection)))
			},
			_ => return None,
		};
		let (target_node, target_tree) = n.locate();
		Some(ActionRequest { action, data, target_tree, target_node })
	}
}
