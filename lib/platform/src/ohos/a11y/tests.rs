use accesskit::{Affine, Node, NodeId, TextPosition, TreeId, TreeInfo, Vec2};

use super::*;

const ROOT: NodeId = NodeId(0);
const LIST: NodeId = NodeId(1);
const ALLOW: NodeId = NodeId(0x1_0000_0007);
const DENY: NodeId = NodeId(0x3_0000_0007);
const FIELD: NodeId = NodeId(9);
const RUN: NodeId = NodeId(10);

fn node(role: Role, bounds: [f64; 4]) -> Node {
	let mut n = Node::new(role);
	let [x, y, w, h] = bounds;
	n.set_bounds(Rect::new(x, y, x + w, y + h));
	n
}

fn button(label: &str, y: f64) -> Node {
	let mut b = node(Role::Button, [0., y, 60., 20.]);
	b.set_label(label);
	b.add_action(Action::Click);
	b
}

fn update(nodes: Vec<(NodeId, Node)>, focus: NodeId) -> TreeUpdate {
	TreeUpdate {
		tree: nodes
			.iter()
			.any(|(id, _)| *id == ROOT)
			.then(|| TreeInfo::new(ROOT)),
		tree_id: TreeId::ROOT,
		nodes,
		focus,
	}
}

fn page() -> TreeUpdate {
	let mut root = node(Role::Window, [0., 0., 120., 200.]);
	root.set_children([LIST, FIELD]);
	let mut list = node(Role::List, [0., 0., 100., 50.]);
	list.set_children([ALLOW, DENY, NodeId(8)]);
	list.set_clips_children();
	list.add_action(Action::ScrollDown);
	list.set_transform(Affine::translate(Vec2::new(5., 10.)));
	let mut field = node(Role::TextInput, [0., 80., 100., 20.]);
	field.set_children([RUN]);
	field.set_label("Message");
	field.set_value("甲😀乙");
	field.set_placeholder("Draft");
	field.add_action(Action::Focus);
	field.add_action(Action::SetValue);
	field.add_action(Action::SetTextSelection);
	let pos = TextPosition { node: RUN, character_index: 2 };
	field.set_text_selection(TextSelection { anchor: pos, focus: pos });
	let mut run = node(Role::TextRun, [0., 80., 100., 20.]);
	run.set_value("甲😀乙");
	run.set_character_lengths([3, 4, 3]);
	update(
		vec![
			(ROOT, root),
			(LIST, list),
			(ALLOW, button("允许", 0.)),
			(DENY, button("拒绝", 40.)),
			(NodeId(8), button("Outside", 70.)),
			(FIELD, field),
			(RUN, run),
		],
		FIELD,
	)
}

fn provider() -> Provider {
	let mut p = Provider::default();
	p.switch(5);
	p.view = Geometry { origin: [9, 11], pixels: [240, 480], insets: [1, 19, 0, 0, 0], scale: 2. };
	p.update(page());
	p
}

fn find(p: &Provider, text: &str) -> i64 {
	let hits = p.query(-1, 1, 0, text).unwrap();
	assert_eq!(hits.len(), 1);
	i64::from(hits[0].id)
}

#[test]
fn visible_descendants_keep_parent_ids_and_clipped_screen_bounds() {
	let p = provider();
	let all = p.query(-1, 0, 8, "").unwrap();
	assert_eq!(all.len(), 5);
	let [root, list, allow, deny, field] = &all[..] else {
		unreachable!()
	};
	assert_eq!(root.children, [i64::from(list.id), i64::from(field.id)]);
	assert_eq!(list.children, [i64::from(allow.id), i64::from(deny.id)]);
	assert_eq!(deny.parent, list.id);
	assert_eq!(deny.rect, [20, 130, 140, 150]);
	assert_eq!(deny.component, c"Button");
	assert!(deny.enabled && !deny.editable && !deny.selected && deny.toggled.is_none());
	assert_eq!(p.query(-1, 0, 4, "").unwrap().len(), 3);
	assert!(p.query(-1, 1, 0, "Outside").unwrap().is_empty());
	assert!(
		p.query(i64::from(list.id), 1, 0, "Message")
			.unwrap()
			.is_empty()
	);
	let related = p.query(find(&p, "拒绝"), 0, 3, "").unwrap();
	assert_eq!(related.iter().map(|i| i.id).collect::<Vec<_>>(), [
		deny.id, list.id, root.id, allow.id
	]);
	assert_eq!(
		p.request(i64::from(list.id), FORWARD, None, 0, 0)
			.unwrap()
			.action,
		Action::ScrollDown
	);
	assert!(p.query(i64::MAX, 0, 0, "").is_none());
}

#[test]
fn reader_focus_does_not_type_or_approve() {
	let mut p = provider();
	let allow = find(&p, "允许");
	let deny = find(&p, "拒绝");
	assert_ne!(allow, deny);
	assert_eq!(p.query(allow, 3, 2, "").unwrap()[0].id, deny as i32);
	assert_eq!(p.query(allow, 3, 16, "").unwrap()[0].id, deny as i32);
	assert_eq!(p.query(deny, 3, 32, "").unwrap()[0].id, allow as i32);
	assert!(p.request(deny, GAIN, None, 0, 0).is_none());
	p.focus(deny, true).unwrap();
	let hit = &p.query(-1, 2, 2, "").unwrap()[0];
	assert!(hit.reader && !hit.focused && hit.actions & CLEAR != 0);
	assert_eq!(hit.id, deny as i32);
	assert_eq!(p.query(-1, 2, 1, "").unwrap()[0].id, find(&p, "Message") as i32);
	assert!(p.focus(allow, false).is_none());
	assert_eq!(p.focus(-1, false), Some(deny as i32));
	assert!(p.query(-1, 2, 2, "").is_none());
	let request = p.request(deny, CLICK, None, 0, 0).unwrap();
	assert_eq!(request.action, Action::Click);
	assert_eq!(request.target_node, DENY);
	assert!(p.accepts(5, deny as i32, &request));
	assert!(!p.accepts(6, deny as i32, &request));
}

#[test]
fn queued_approval_expires_on_disable_relabel_removal_and_surface_change() {
	let mut p = provider();
	let deny = find(&p, "拒绝");
	let request = p.request(deny, CLICK, None, 0, 0).unwrap();
	let mut disabled = button("拒绝", 40.);
	disabled.set_disabled();
	p.update(update(vec![(DENY, disabled)], FIELD));
	assert!(!p.accepts(5, deny as i32, &request));
	assert!(p.request(deny, CLICK, None, 0, 0).is_none());
	p.update(update(vec![(DENY, button("允许一次", 40.))], FIELD));
	assert!(p.request(deny, CLICK, None, 0, 0).is_none());
	let new_id = find(&p, "允许一次");
	p.focus(new_id, true).unwrap();
	let mut list = node(Role::List, [0., 0., 100., 50.]);
	list.set_children([ALLOW]);
	p.update(update(vec![(LIST, list)], FIELD));
	assert!(p.query(new_id, 0, 0, "").is_none());
	assert!(p.query(-1, 2, 2, "").is_none());
	let allow = find(&p, "允许");
	p.switch(0);
	assert!(p.query(-1, 0, 0, "").is_none());
	p.switch(7);
	p.update(page());
	assert!(p.request(allow, CLICK, None, 0, 0).is_none());
}

#[test]
fn streaming_changes_refresh_content_without_interrupting_reader_focus() {
	let mut p = provider();
	let id = find(&p, "拒绝");
	p.focus(id, true).unwrap();
	let mut text = node(Role::Label, [0., 30., 60., 10.]);
	text.set_value("你好");
	assert_eq!(p.update(update(vec![(NodeId(8), text.clone())], FIELD)), [(0, "content")]);
	let before = find(&p, "你好");
	text.set_value("你好世界");
	assert!(
		p.update(update(vec![(NodeId(8), text.clone())], FIELD))
			.is_empty()
	);
	assert_eq!(find(&p, "世界"), before);
	assert_eq!(p.query(-1, 2, 2, "").unwrap()[0].id, id as i32);
	p.focus(before, true).unwrap();
	text.set_value("你好世界！");
	assert_eq!(p.update(update(vec![(NodeId(8), text)], FIELD)), [(before as i32, "text")]);
	assert_eq!(p.update(page()), [(0, "content")]);
	assert!(p.request(id, CLICK, None, 0, 0).is_none());
}

#[test]
fn native_selection_uses_utf16_and_rejects_half_an_emoji() {
	let p = provider();
	let id = find(&p, "Message");
	let info = &p.query(id, 0, 0, "").unwrap()[0];
	assert!(info.editable && info.focused);
	assert_eq!(info.selection, Some([3, 3]));
	assert_eq!(p.request(id, CLICK, None, 0, 0).unwrap().target_node, FIELD);
	assert_eq!(
		p.request(id, SET_TEXT, Some("你好"), 0, 0).unwrap().data,
		Some(ActionData::Value("你好".into()))
	);
	assert!(p.request(id, CURSOR, None, 2, 2).is_none());
	assert!(p.request(id, SELECT, None, 0, 9).is_none());
	assert_eq!(
		p.request(id, SELECT, None, 3, 1).unwrap().data,
		Some(ActionData::SetTextSelection(TextSelection {
			anchor: TextPosition { node: RUN, character_index: 2 },
			focus:  TextPosition { node: RUN, character_index: 1 },
		}))
	);
}

#[test]
fn password_value_hint_runs_and_selection_never_reach_queries_or_actions() {
	let mut p = provider();
	let mut secret = node(Role::PasswordInput, [0., 80., 100., 20.]);
	secret.set_children([RUN]);
	secret.set_label("Password");
	secret.set_value("private");
	secret.set_placeholder("private");
	secret.add_action(Action::SetValue);
	secret.add_action(Action::Focus);
	p.update(update(vec![(FIELD, secret.clone())], FIELD));
	let id = find(&p, "Password");
	let info = &p.query(id, 0, 8, "").unwrap()[0];
	assert!(info.password && info.selection.is_none() && info.children.is_empty());
	assert!(p.query(-1, 1, 0, "private").unwrap().is_empty());
	assert!(p.query(-1, 1, 0, "甲").unwrap().is_empty());
	assert!(p.request(id, SET_TEXT, Some("value"), 0, 0).is_none());
	assert_eq!(p.request(id, CLICK, None, 0, 0).unwrap().target_node, FIELD);
	p.focus(id, true).unwrap();
	secret.set_value("new secret");
	secret.set_label("new secret");
	let pos = TextPosition { node: RUN, character_index: 1 };
	secret.set_text_selection(TextSelection { anchor: pos, focus: pos });
	assert!(p.update(update(vec![(FIELD, secret)], FIELD)).is_empty());
	assert!(p.query(-1, 1, 0, "new secret").unwrap().is_empty());
}

#[test]
fn edits_notify_the_existing_field_once_with_the_latest_utf16_selection() {
	let mut p = provider();
	let id = find(&p, "Message") as i32;
	let original = |key| {
		page()
			.nodes
			.into_iter()
			.find(|(id, _)| *id == key)
			.unwrap()
			.1
	};
	let mut run = original(RUN);
	let mut field = original(FIELD);
	field.set_value("甲😀乙丙");
	run.set_value("甲😀乙丙");
	run.set_character_lengths([3, 4, 3, 3]);
	let edit = update(vec![(FIELD, field.clone()), (RUN, run.clone())], FIELD);
	assert_eq!(p.update(edit), [(id, "text")]);
	assert_eq!(p.query(i64::from(id), 0, 0, "").unwrap()[0].selection, Some([3, 3]));
	field.set_value("甲😀乙丁");
	run.set_value("甲😀乙丁");
	let pos = |character_index| TextPosition { node: RUN, character_index };
	field.set_text_selection(TextSelection { anchor: pos(4), focus: pos(4) });
	let edit = update(vec![(FIELD, field.clone()), (RUN, run)], FIELD);
	assert_eq!(p.update(edit), [(id, "text")]);
	let hit = &p.query(i64::from(id), 0, 0, "").unwrap()[0];
	assert_eq!(hit.value.as_c_str(), c"甲😀乙丁");
	assert_eq!(hit.selection, Some([5, 5]));
	field.set_text_selection(TextSelection { anchor: pos(4), focus: pos(1) });
	assert_eq!(p.update(update(vec![(FIELD, field.clone())], FIELD)), [(id, "selected")]);
	assert_eq!(p.query(i64::from(id), 0, 0, "").unwrap()[0].selection, Some([5, 1]));
	assert!(
		p.update(update(vec![(FIELD, field.clone())], FIELD))
			.is_empty()
	);
	field.set_text_selection(TextSelection { anchor: pos(2), focus: pos(2) });
	assert_eq!(p.update(update(vec![(FIELD, field)], FIELD)), [(id, "selected")]);
	assert_eq!(p.query(i64::from(id), 0, 0, "").unwrap()[0].selection, Some([3, 3]));
}

#[test]
fn selection_and_check_changes_notify_only_visible_controls() {
	let mut p = provider();
	let id = find(&p, "允许") as i32;
	let mut control = button("允许", 0.);
	control.set_selected(true);
	assert_eq!(p.update(update(vec![(ALLOW, control.clone())], FIELD)), [(id, "selected")]);
	assert!(p.query(i64::from(id), 0, 0, "").unwrap()[0].selected);
	control.set_selected(false);
	assert_eq!(p.update(update(vec![(ALLOW, control.clone())], FIELD)), [(id, "selected")]);
	control.set_toggled(Toggled::True);
	assert_eq!(p.update(update(vec![(ALLOW, control.clone())], FIELD)), [(id, "selected")]);
	control.set_hidden();
	control.set_toggled(Toggled::False);
	assert_eq!(p.update(update(vec![(ALLOW, control)], FIELD)), [(0, "content")]);
	assert!(p.query(i64::from(id), 0, 0, "").is_none());
}
