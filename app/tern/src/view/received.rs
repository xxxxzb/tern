//! Pictures another app shared with Tern: Tern in the share sheet of
//! Photos, a screenshot or Files (iOS's share extension, Android's
//! `ACTION_SEND`, HarmonyOS Share Kit).
//!
//! The system hands over copies
//! ([`SystemEvent::Received`](stencil_window::system::SystemEvent::Received)) and
//! Tern asks which chat they go to ([`received`]): every pane whose program
//! takes attachments ([`super::surface::attaches`]), by session, the chat on
//! screen first and ticked. The phone shell asks in a [`phone_sheet`] of
//! switcher rows; a wider window (an iPad) in a dialog over the same list,
//! ↑ ↓ and ↵ choosing. Choosing shows that chat and attaches the pictures to
//! its prompt as + › Photo Library would ([`super::attach::shared`]).
//!
//! Tern launched for the share lists nothing until its hosts connect: the
//! list fills in as their sessions arrive, saying meanwhile
//! which host it waits for. Cancel drops the pictures; their copies stay
//! where the system put them, which a share a day later clears. Another
//! share while the chooser shows joins the pictures waiting. HarmonyOS
//! accepts one at a time and removes it on dismissal or expiry.
//!
//! On iOS the share extension brings Tern forward by opening
//! [`SHARE_URL`], which asks for nothing more ([`open_url`]): its pictures
//! arrive as their own event.

use std::path::PathBuf;

use stencil_i18n::tr;
use stencil_kit::{DialogHandle, Listbox, ListboxAction, ListboxHandle, ListboxQuery, ListboxRow};
use stencil_ui::{Document, EventKind, NodeId, ui};

use super::{
	Tern,
	deck::{self, Card, Deck},
	phone,
	phone_sheet::{self, Detent, Dismiss, Spec},
	phone_switch,
	reactive::{self, Change, Phase, Reaction},
};
use crate::session::{Session, hosts::host_of};

const RECEIVED: stencil_ui::Sheet = stencil_ui::sheet!("../../styles/received.css");

pub(in crate::view) fn install(app: &mut Tern) {
	reactive::install::<Received>(&mut app.ui, app.stage.root(), ());
}

impl Reaction for Received {
	type Props = ();

	const PHASE: Phase = Phase::Effects;
	const SCREENS: bool = true;

	fn react(app: &mut Tern, _: NodeId, _: &(), _: Change) {
		let Some(chooser) = &app.received.chooser else {
			return;
		};
		#[cfg(target_env = "ohos")]
		if stencil_platform::ohos::share::remaining(&app.received.files).is_none() {
			let opened = app.received.opened;
			dismiss(app);
			dropped(app, opened);
			return;
		}
		let chats = chats(&app.session);
		let waiting = chats.is_empty().then(|| match app.session.arriving() {
			Some(host) => tr!("stage.received.connecting_to", host = &host.name),
			None => tr!("stage.received.no_chats").into_owned(),
		});
		let headed = chats.iter().any(|c| c.space != chats[0].space);
		match chooser {
			Chooser::Sheet(page) => sheet(&mut app.ui, *page, &chats, headed, waiting.as_deref()),
			Chooser::Dialog(dialog, list) => {
				dialog_rows(&mut app.ui, dialog.body, *list, chats, headed, waiting.as_deref());
			},
		}
	}
}

/// What Tern's iOS share extension opens to bring Tern forward once it
/// saved the pictures for it.
pub const SHARE_URL: &str = "tern://share";

/// Shared pictures waiting for a chat, and the chooser asking for one (a
/// field of the app).
#[derive(Default)]
pub struct Received {
	/// The pictures, in the order they were shared.
	files:   Vec<PathBuf>,
	/// The chooser on screen.
	chooser: Option<Chooser>,
	/// Choosers opened so far: a chooser's close drops the pictures only
	/// while it is the latest (another share reopens it).
	opened:  u64,
}

/// The chooser's native surface. The listbox owns its selection and rows.
enum Chooser {
	/// The phone sheet's page.
	Sheet(NodeId),
	/// The dialog and its keyboard-navigable list.
	Dialog(DialogHandle, ListboxHandle),
}

/// A chat the pictures can go to.
struct Chat {
	/// The session's stable identity, independent of its heading.
	space:   u64,
	/// Its pane.
	target:  Destination,
	/// Its program's icon.
	card:    Card,
	/// What it is called.
	title:   String,
	/// Where it works.
	place:   String,
	/// Its session's name (and host's, while several hosts have sessions).
	session: String,
	/// It is on screen.
	on:      bool,
}

/// Another app shared `paths` with Tern: asks which chat they go to.
pub fn received(app: &mut Tern, paths: &[PathBuf]) {
	if paths.is_empty() {
		return;
	}
	#[cfg(target_env = "ohos")]
	let Some(remaining) = stencil_platform::ohos::share::remaining(paths) else {
		stencil_platform::ohos::share::discard(paths);
		return;
	};
	tracing::info!(files = paths.len(), "pictures shared with Tern");
	#[cfg(target_env = "ohos")]
	app.received.files.clear();
	app.received.files.extend_from_slice(paths);
	// A phone client takes the shell its width calls for first, which no
	// render may have applied yet (Tern launched for the share).
	if phone::client(app) {
		phone::apply(app);
	}
	app.received.opened += 1;
	let opened = app.received.opened;
	dismiss(app);
	let (title, sub) = heading(&app.received.files);
	if phone::on(app) {
		let spec = Spec::new(title)
			.sub(sub)
			.dismiss(Dismiss::Cancel)
			.at(Detent::Medium)
			.class("rc-sheet")
			.on_close(move |app| dropped(app, opened));
		phone_sheet::open(app, spec, |app, parts| {
			app.ui.on_action(parts.page, move |doc, choice: &Choose| {
				let target = choice.0.clone();
				super::defer(doc, move |app| choose(app, opened, target));
				true
			});
			app.received.chooser = Some(Chooser::Sheet(parts.page));
		});
	} else {
		let body = app.ui.body();
		let dialog = stencil_kit::Dialog::new(title)
			.subtitle(sub)
			.dismiss_on_backdrop()
			.on_close(move |doc| crate::view::defer(doc, move |app| dropped(app, opened)))
			.open(&mut app.ui, body);
		app.ui.add_class(dialog.card, "rc-dialog");
		app.ui
			.attach_component_sheets(dialog.body, "tn-received", &[RECEIVED]);
		let list = Listbox::new(Vec::new())
			.class("rc-list")
			.initial_selection(true)
			.virtual_rows(false)
			.mount(&mut app.ui, dialog.body);
		app.ui
			.attach_component_sheets(list.root, "tn-received-list", &[
				stencil_kit::LISTBOX_SHEET,
				RECEIVED,
			]);
		app.ui.on(dialog.card, EventKind::KeyDown, move |doc, ev| {
			if doc.attr(list.root, "hidden").is_none() && list.key(doc, ev, ListboxQuery::Empty) {
				ev.prevent();
			}
		});
		app.ui
			.on_action(list.root, move |doc, action: &ListboxAction| {
				if let ListboxAction::Activate(i, _) = *action
					&& let Some(target) = doc
						.state::<Destinations>(list.root)
						.and_then(|d| d.0.get(i))
						.cloned()
				{
					super::defer(doc, move |app| choose(app, opened, target));
				}
				true
			});
		app.received.chooser = Some(Chooser::Dialog(dialog, list));
	}
	#[cfg(target_env = "ohos")]
	if let Some(chooser) = &app.received.chooser {
		let owner = match chooser {
			Chooser::Sheet(page) => *page,
			Chooser::Dialog(dialog, _) => dialog.body,
		};
		app.ui
			.after_for(owner, remaining.as_secs_f64() * 1000.0, move |doc| {
				super::defer(doc, move |app| {
					if app.received.opened == opened && app.received.chooser.is_some() {
						dismiss(app);
						dropped(app, opened);
					}
				});
			});
	}
	app.render();
}

/// Whether `url` is [`SHARE_URL`]: the pictures it stands for arrive as
/// [`received`]'s event, so it asks for nothing.
pub fn open_url(url: &str) -> bool {
	url == SHARE_URL
}

/// The chooser's title and the line under it: one picture's name, else how
/// many.
fn heading(files: &[PathBuf]) -> (String, String) {
	let sub = if let [one] = files {
		#[cfg(target_env = "ohos")]
		let name = image_name(one);
		#[cfg(not(target_env = "ohos"))]
		let name = super::upload::name_of(one);
		name
	} else {
		tr!("stage.received.pictures", count = files.len())
	};
	(tr!("stage.received.attach_to_a_chat").into_owned(), sub)
}

#[cfg(target_env = "ohos")]
pub(super) fn image_name(path: &std::path::Path) -> String {
	format!("Image.{}", path.extension().unwrap_or_default().to_string_lossy())
}

/// Every chat that takes attachments, by session (the one on screen first,
/// then the switcher's order), each session's in its tabs' order with the
/// chat on screen leading.
fn chats(s: &Session) -> Vec<Chat> {
	let focus = s.focus_id();
	let front = focus.and_then(|id| s.pane_tab(id)).map(|t| t.space);
	let mut spaces: Vec<_> = s.spaces.iter().collect();
	spaces.sort_by_key(|space| Some(space.id) != front);
	let hosts = spaces
		.first()
		.is_some_and(|first| spaces.iter().any(|sp| host_of(sp.id) != host_of(first.id)));
	let mut chats = Vec::new();
	for space in spaces {
		let session = match s.host(host_of(space.id)).filter(|_| hosts) {
			Some(host) => {
				tr!("stage.received.session_on_host", session = &space.name, host = &host.name)
			},
			None => space.name.clone(),
		};
		for tab in s.tabs.iter().filter(|t| t.space == space.id) {
			for id in tab.root.leaves() {
				let Some((p, target)) = destination(s, id) else {
					continue;
				};
				chats.push(Chat {
					space: space.id,
					target,
					card: Card { mark: None, ..Card::of(s, p) },
					title: p.label(),
					place: s.place(p).label,
					session: session.clone(),
					on: focus == Some(id),
				});
			}
		}
	}
	// Its session is first: leading the list, the chat on screen leads it.
	if let Some(at) = chats.iter().position(|c| c.on) {
		let on = chats.remove(at);
		chats.insert(0, on);
	}
	chats
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Destination {
	pub(super) pane: u64,
	#[cfg(target_env = "ohos")]
	chat:            ChatIdentity,
}

#[cfg(any(test, target_env = "ohos"))]
#[derive(Clone, PartialEq, Eq, Hash)]
struct ChatIdentity {
	space:       u64,
	incarnation: u64,
	connection:  u64,
	surface:     Option<stencil_term::surface::InstanceUid>,
	session:     Option<String>,
}

#[cfg(any(test, target_env = "ohos"))]
impl ChatIdentity {
	fn capture(
		pane: &crate::session::Pane,
		space: u64,
		incarnation: u64,
		client: &crate::daemon::client::Client,
	) -> Option<Self> {
		let id = crate::session::hosts::native(pane.id);
		let connection = client.conn_id();
		if !pane.alive()
			|| pane.hibernated
			|| pane.waking
			|| pane.restart_id.is_some()
			|| !super::surface::attaches(pane)
			|| client.holds_input()
			|| !client.in_sync(id)
			|| client.screen_waits(id)
			|| client.conn_id() != connection
		{
			return None;
		}
		let surface = pane.term.as_ref()?.screen().surfaces().live();
		Some(Self {
			space,
			incarnation,
			connection,
			surface: surface.map(|s| s.doc().epoch().instance()),
			session: pane.omp_session().map(str::to_owned),
		})
	}
}

fn destination(s: &Session, id: u64) -> Option<(&crate::session::Pane, Destination)> {
	let pane = s.pane(id)?;
	#[cfg(not(target_env = "ohos"))]
	if !super::surface::attaches(pane) {
		return None;
	}
	#[cfg(target_env = "ohos")]
	let chat = {
		let host = s.remote_host_of(id)?;
		let tab = s.pane_tab(id)?;
		if host.link.state != crate::session::hosts::HostState::Connected
			|| host_of(tab.space) != host.id
		{
			return None;
		}
		ChatIdentity::capture(pane, tab.space, host.link.incarnation, host.link.client()?)?
	};
	Some((pane, Destination {
		pane: id,
		#[cfg(target_env = "ohos")]
		chat,
	}))
}

impl Destination {
	pub(super) fn current(&self, s: &Session) -> bool {
		destination(s, self.pane).is_some_and(|(_, now)| now == *self)
	}
}

struct Choose(Destination);

fn sheet(ui: &mut Document, page: NodeId, chats: &[Chat], headed: bool, waiting: Option<&str>) {
	let groups = chats.chunk_by(|a, b| a.space == b.space);
	ui!(retain ui, page =>
		<div>
			if let Some(text) = waiting { <p class="pw-none">{text}</p> }
			for group in groups, key = group[0].space {
				<div>
					if headed { <h3 class="ps-section">{&group[0].session}</h3> }
					{|doc, parent| chat_group(doc, parent, group)}
				</div>
			}
		</div>
	);
}

fn chat_group(ui: &mut Document, parent: NodeId, chats: &[Chat]) -> NodeId {
	let group = ui!(retain ui, parent =>
		<div class="ps-group" role="group" aria-label={chats[0].session.as_str()}/>
	);
	ui.reconcile_children(
		group,
		chats.iter().map(|c| (group, c.target.clone(), c)),
		|doc, parent, target, chat| {
			let target = (*target).clone();
			let deck = Deck { cards: vec![chat.card], ..Deck::default() };
			let row = phone_switch::item(doc, parent, &deck, &chat.title, &chat.place, chat.on, false);
			doc.on(row, EventKind::Click, move |doc, ev| {
				doc.emit(ev.current, Choose(target.clone()));
			});
			row
		},
		|doc, row, _, chat| {
			let deck = Deck { cards: vec![chat.card], ..Deck::default() };
			phone_switch::patch_item(doc, row, &deck, &chat.title, &chat.place, chat.on, false);
		},
	);
	group
}

/// The listbox activates a source index, not a row's position on screen.
struct Destinations(Vec<Destination>);

fn dialog_rows(
	ui: &mut Document,
	body: NodeId,
	list: ListboxHandle,
	chats: Vec<Chat>,
	headed: bool,
	waiting: Option<&str>,
) {
	ui!(retain ui, body => <p class="rc-none" hidden={waiting.is_none()}>{waiting}</p>);
	ui.set_attr(list.root, "hidden", chats.is_empty());
	let mut destinations = ui
		.state_mut::<Destinations>(list.root)
		.map(|d| std::mem::take(&mut d.0))
		.unwrap_or_default();
	destinations.clear();
	let mut chats = chats;
	let rows = chats
		.iter_mut()
		.map(|c| {
			destinations.push(c.target.clone());
			ListboxRow {
				group: if headed {
					std::mem::take(&mut c.session)
				} else {
					String::new()
				},
				label: std::mem::take(&mut c.title),
				detail: std::mem::take(&mut c.place),
				selected: c.on,
				#[cfg(target_env = "ohos")]
				key: Some(stencil_hash::hash(&c.target)),
				#[cfg(not(target_env = "ohos"))]
				key: Some(c.target.pane),
				..ListboxRow::default()
			}
		})
		.collect();
	list.set_rows(ui, rows, "");
	for (index, row) in list.shown_nodes(ui) {
		if let Some(lead) = ui.children(row).first().copied() {
			ui.remove_attr(lead, "hidden");
			let deck = Deck { cards: vec![chats[index].card], ..Deck::default() };
			ui!(patch ui, lead => <span class="ck-ic">{deck::IconStack(&deck)}</span>);
		}
	}
	ui.set_state(list.root, Destinations(destinations));
}

/// Shows the chosen chat and attaches the pictures to its prompt.
fn choose(app: &mut Tern, opened: u64, target: Destination) {
	#[cfg(target_env = "ohos")]
	app.stage.reclaim_terms(&mut app.session);
	let pane = target.pane;
	if opened != app.received.opened
		|| app.received.chooser.is_none()
		|| !target.current(&app.session)
	{
		return;
	}
	#[cfg(target_env = "ohos")]
	if stencil_platform::ohos::share::remaining(&app.received.files).is_none() {
		dismiss(app);
		dropped(app, opened);
		return;
	}
	let files = std::mem::take(&mut app.received.files);
	dismiss(app);
	tracing::debug!(pane, files = files.len(), "shared pictures go to a chat");
	app.session.focus(pane);
	app.render();
	super::attach::shared(app, &target, &files);
	#[cfg(target_env = "ohos")]
	stencil_platform::ohos::share::discard(&files);
}

/// Closes the chooser on screen, if any.
fn dismiss(app: &mut Tern) {
	match app.received.chooser.take() {
		Some(Chooser::Sheet(_)) => phone_sheet::close(app),
		Some(Chooser::Dialog(dialog, _)) => dialog.close(&mut app.ui),
		None => {},
	}
}

/// Chooser `opened` was dismissed (Cancel, Esc, the scrim): the pictures go
/// with it, unless a later share reopened it.
fn dropped(app: &mut Tern, opened: u64) {
	if app.received.opened == opened {
		#[cfg(target_env = "ohos")]
		stencil_platform::ohos::share::discard(&app.received.files);
		app.received.files.clear();
		app.received.chooser = None;
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{
		daemon::{
			client::Client,
			wire::{PULL_LEVEL, Reply},
		},
		session::{hosts::tagged, tests::Played},
		settings::Settings,
	};

	#[test]
	fn a_shared_picture_requires_the_same_synced_chat_until_paste() {
		let mut session = Session::new(Settings::default(), PathBuf::from("/tmp"), true);
		let id = session.focus_id().unwrap();
		let pane = session.pane_mut(id).unwrap();
		pane.id = tagged(1, 7);
		let mut screen = stencil_term::Screen::new(80, 24);
		screen.feed(b"\x1b[?5522h");
		let inbox = stencil_term::Inbox::new();
		pane.term = Some(stencil_term::Terminal::remote(screen, Played, &inbox));

		let client = Client::replaying(PULL_LEVEL);
		client.replay(Reply::Panes { epoch: 1, panes: vec![7] });
		client.prioritize(&[7], 1);
		let capture = |pane: &crate::session::Pane, space, link| {
			ChatIdentity::capture(pane, space, link, &client)
		};
		assert!(capture(pane, 1, 1).is_none());
		client.replay(Reply::Synced {
			pane:       7,
			seq:        0,
			lines:      0,
			replayed:   false,
			gone:       false,
			generation: 0,
			child_pid:  None,
		});
		let chosen = capture(pane, 1, 1).unwrap();
		assert!(capture(pane, 1, 1).as_ref() == Some(&chosen));
		assert!(capture(pane, 1, 2).as_ref() != Some(&chosen));
		assert!(capture(pane, 2, 1).as_ref() != Some(&chosen));
		client.hold_input(true);
		assert!(capture(pane, 1, 1).is_none());
		client.hold_input(false);
		pane
			.term
			.as_mut()
			.unwrap()
			.screen_mut()
			.feed(b"\x1b[?5522l");
		assert!(capture(pane, 1, 1).is_none());
	}
}
