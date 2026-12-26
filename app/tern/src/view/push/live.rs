//! The live surfaces the window shows itself: one per remote host, on the
//! Lock Screen (an iOS Live Activity, an Android ongoing notification).
//!
//! A host posts its own surface through the push gateway once its phone is
//! gone, but only the app can start one while it is still there (iOS starts
//! none from the background), and nothing is as current as what the window
//! already knows. So when the app leaves the front and a host that
//! acknowledged its grant with live activities has an agent under way, the
//! window shows that host's surface from the same [`crate::activity`] the
//! host posts with, sealed with the grant's key, and keeps it current
//! while the app still runs. Back in front it ends every held grant's
//! surface, whoever started it: the user is looking at Tern (and again
//! when its host attaches, which may have pushed one meanwhile). Live
//! Activity turned off ends them as well. [`step`] decides, per host.
//!
//! What the window cannot know stays the host's: an approval's `ask`,
//! which only the host mints, so a surface shown from here says the
//! question without buttons, and the host is nudged to post where it
//! stands, buttons included ([`Live::nudged`]); and the alert, which the
//! host's post of the same change gives (or its notification, when the
//! post cannot go), so nothing shown from here alerts a second time.
//!
//! A state shown from here must not hide a later one the host pushes, nor
//! show over a newer one: a view never goes back to a lower `seq`. The
//! window does not hear the host's numbers, so both count the same way, in
//! Unix milliseconds that only grow ([`next_seq`]).

use stencil_window::system::{LiveActivity, LiveActivityEnd};

use super::acknowledged;
use crate::{
	activity::{self, Shown},
	attention::AttentionState,
	inbox::{Entry, Kind},
	session::{
		Pane, Session,
		hosts::{HostId, host_of},
	},
	view::Tern,
};

/// Seconds until a surface shown from here may call itself stale, as the
/// host's posts say: the app may be suspended right after, and a host that
/// cannot be reached pushes nothing.
const STALE_S: u32 = 180;

/// What the window last did about a grant's surface, since the app last
/// came to the front or left it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Mark {
	/// It showed this.
	Shown(Shown),
	/// It ended it.
	Ended,
}

/// What was done about one grant's surface, and on which connection.
#[derive(Debug)]
struct Done {
	/// The grant.
	grant: String,
	/// The number of the connection its host was on (`None`: not
	/// attached): a host on another one may have pushed since, so what
	/// was done no longer holds.
	conn:  Option<u64>,
	/// What was done.
	mark:  Mark,
}

/// A remote pane's state and when the window first saw it in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stood {
	/// The pane.
	pane:  u64,
	/// What its program does.
	state: AttentionState,
	/// When it was first seen doing so (Unix seconds).
	since: u64,
	/// It was there at the last look.
	here:  bool,
}

/// The surfaces the window shows itself.
#[derive(Debug, Default)]
pub(super) struct Live {
	/// Whether the app was in front at the last look: the marks hold for
	/// one stretch in front or away.
	front: Option<bool>,
	/// What was done about each grant's surface in this stretch.
	marks: Vec<Done>,
	/// Where the remote panes stand, and since when.
	stood: Vec<Stood>,
	/// The `seq` of the last state shown.
	seq:   u64,
	/// How many times each grant's surface was shown waiting on the user.
	asks:  Vec<(String, u64)>,
	#[cfg(any(target_env = "ohos", test))]
	local: Option<LocalTask>,
}

impl Live {
	/// How many times the surface of grant `grant`'s host was shown from
	/// here waiting on the user, so without the approval's buttons: its
	/// host is handed the grant again each time, which makes it post them.
	pub(super) fn nudged(&self, grant: &str) -> u64 {
		self
			.asks
			.iter()
			.find(|(of, _)| of == grant)
			.map_or(0, |(_, times)| *times)
	}
}

/// What the window does about one host's surface now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
	/// Nothing.
	Leave,
	/// Shows it, or updates it to what the host's agents do now.
	Show,
	/// Ends it at once.
	End,
}

/// What to do about the surface of one grant's host.
///
/// `front`: whether the app is in front (`None`: the system has not said).
/// `asked`: Live Activity is on. `posts`: the host acknowledged the grant
/// with live activities on the connection it is on. `mark`: what was done
/// in this stretch in front or away, on that connection. `now`: what the
/// host's agents amount to, as far as the window knows.
///
/// In front, or with Live Activity off, the surface ends, once. Away, a
/// host that posts gets its surface when an agent is under way, an update
/// whenever what it shows changed, and its end once nothing is left to
/// show. A host that does not post (not attached, an older daemon) is left
/// to itself: what the window knows of it is not current.
fn step(
	front: Option<bool>,
	asked: bool,
	posts: bool,
	mark: Option<&Mark>,
	now: Option<&Shown>,
) -> Step {
	let Some(front) = front else {
		return Step::Leave;
	};
	if front || !asked {
		return if mark == Some(&Mark::Ended) {
			Step::Leave
		} else {
			Step::End
		};
	}
	if !posts {
		return Step::Leave;
	}
	match (mark, now) {
		(Some(Mark::Shown(last)), Some(now)) if last == now => Step::Leave,
		(Some(Mark::Shown(_)), Some(_)) => Step::Show,
		(Some(Mark::Shown(_)), None) => Step::End,
		// A turn that ended before the user left is no news to start with.
		(_, Some(now)) if now.working > 0 || now.waiting > 0 => Step::Show,
		_ => Step::Leave,
	}
}

/// The `seq` of the next state shown from here, after `last`: the time in
/// Unix milliseconds (`now_ms`), as the hosts number their posts, and above
/// `last` whatever the clock did.
const fn next_seq(last: u64, now_ms: u64) -> u64 {
	let after = last.saturating_add(1);
	if now_ms > after { now_ms } else { after }
}

/// Brings `stood` up to where `panes` stand at `now` (Unix seconds): a
/// pane keeps its `since` while its state stays, a new state begins now,
/// and panes that are gone are dropped.
fn track(stood: &mut Vec<Stood>, panes: impl Iterator<Item = (u64, AttentionState)>, now: u64) {
	for known in stood.iter_mut() {
		known.here = false;
	}
	for (pane, state) in panes {
		match stood.iter_mut().find(|known| known.pane == pane) {
			Some(known) => {
				if known.state != state {
					known.state = state;
					known.since = now;
				}
				known.here = true;
			},
			None => stood.push(Stood { pane, state, since: now, here: true }),
		}
	}
	stood.retain(|known| known.here);
}

/// The inbox entry of the notice pane `pane` waits on, if it has one.
fn notice(s: &Session, pane: u64) -> Option<&Entry> {
	s.inbox
		.entries()
		.iter()
		.find(|e| e.pane == pane && e.kind() == Kind::Waiting)
}

/// What pane `pane`'s program does, read as its host's daemon reads it:
/// what it reports (OSC 7501), and for one that reports nothing, waiting
/// while a notification of its is in the inbox.
fn standing(s: &Session, pane: &Pane) -> AttentionState {
	match pane.status() {
		Some(record) => AttentionState::of(Some(record.state)),
		None if notice(s, pane.id).is_some() => AttentionState::Waiting,
		None => AttentionState::Idle,
	}
}

/// What pane `pane`'s program said of what it does; empty when nothing.
fn message(s: &Session, pane: &Pane) -> String {
	match pane.status() {
		Some(record) => record.msg.clone().unwrap_or_default(),
		None => notice(s, pane.id).map_or_default(|e| e.detail.clone()),
	}
}

/// Host `host`'s panes that are not at rest, as its surface counts them:
/// each since `stood` first saw it so (`now` for one it has not seen).
/// Prompts carry summarized text for display without an id: only the host
/// mints answerable ids.
fn panes(s: &Session, host: HostId, stood: &[Stood], now: u64) -> Vec<activity::Pane> {
	s.panes
		.iter()
		.filter(|pane| host_of(pane.id) == host)
		.filter_map(|pane| {
			let state = standing(s, pane);
			(state != AttentionState::Idle).then(|| {
				let label = pane.label();
				let msg = message(s, pane);
				let since = stood
					.iter()
					.find(|known| known.pane == pane.id)
					.map_or(now, |known| known.since);
				let elapsed_s = u32::try_from(now.saturating_sub(since)).unwrap_or(u32::MAX);
				let screen = pane
					.term
					.as_ref()
					.or(pane.ended.as_ref())
					.map(|t| t.screen());
				let snap = screen
					.map(|sc| {
						let program = pane.program_name();
						crate::agent_snapshot::snapshot(
							sc,
							&program,
							&label,
							state == AttentionState::Finished,
							elapsed_s,
						)
					})
					.unwrap_or_default();
				let ask = if state == AttentionState::Waiting {
					screen
						.and_then(|sc| crate::attention::prompt(sc, &msg))
						.map(|p| activity::Ask {
							id:      String::new(),
							kind:    p.kind,
							text:    p.text,
							short:   p.short,
							detail:  p.detail,
							scopes:  false,
							options: Vec::new(),
							expires: None,
						})
						.or_else(|| {
							(!msg.is_empty()).then(|| {
								let kind = match pane.status().and_then(|r| r.blocker) {
									Some(stencil_term::status::Blocker::Question) => {
										crate::attention::AskKind::Question
									},
									_ => crate::attention::AskKind::Permission,
								};
								let text = crate::agent_snapshot::summarize_question(&msg, 96);
								let short = crate::agent_snapshot::short_question(kind.as_str(), &text);
								activity::Ask {
									id: String::new(),
									kind,
									text,
									short,
									detail: None,
									scopes: false,
									options: Vec::new(),
									expires: None,
								}
							})
						})
				} else {
					None
				};
				activity::Pane {
					label,
					state,
					message: msg,
					since,
					ask,
					app: snap.app,
					vendor: snap.vendor,
					model: snap.model,
					title: snap.title,
					step: snap.step,
					progress: snap.progress,
					tokens: snap.tokens,
					subs: snap.subs,
					done: snap.done.map(activity::Done::from),
				}
			})
		})
		.collect()
}

/// The pane of host `host` that waits on the user, if one does: where a
/// tap on the host's surface leads.
pub(super) fn waiting(s: &Session, host: HostId) -> Option<u64> {
	s.panes
		.iter()
		.find(|pane| host_of(pane.id) == host && standing(s, pane) == AttentionState::Waiting)
		.map(|pane| pane.id)
}

#[cfg(any(target_env = "ohos", test))]
#[derive(Debug, PartialEq, Eq)]
struct LocalTurn {
	pane:       u64,
	connection: u64,
	screen:     u64,
	chat:       stencil_term::SurfaceId,
	turns:      u32,
}

#[cfg(any(target_env = "ohos", test))]
impl LocalTurn {
	fn of(session: &Session, pane: &Pane) -> Option<Self> {
		let link = &session.remote_host_of(pane.id)?.link;
		let term = pane.term.as_ref()?;
		if link.state != crate::session::hosts::HostState::Connected
			|| term.input_held()
			|| pane.hibernated
			|| pane.agent.carly_turn
		{
			return None;
		}
		let chat = term.screen().surfaces().live().filter(|s| s.chat())?;
		Some(Self {
			pane:       pane.id,
			connection: link.incarnation,
			screen:     term.screen_id(),
			chat:       chat.key(),
			turns:      pane.signals.turns,
		})
	}
}

#[cfg(any(target_env = "ohos", test))]
#[derive(Debug)]
struct LocalTask {
	turn:   LocalTurn,
	target: String,
	until:  f64,
	state:  AttentionState,
}

#[cfg(any(target_env = "ohos", test))]
impl LocalTask {
	fn submitted(session: &Session, pane: &Pane, keyboard: bool, until: f64) -> Option<Self> {
		let turn = LocalTurn::of(session, pane)?;
		let state = AttentionState::of(pane.state());
		if matches!(state, AttentionState::Working | AttentionState::Waiting)
			|| pane.agent.pending
			|| pane.agent.prompt.is_some()
			|| pane.unsendable()
		{
			return None;
		}
		let chat = pane.term.as_ref()?.screen().surfaces().get(turn.chat)?;
		if chat.doc().has_blocking_overlay() {
			return None;
		}
		if keyboard {
			let draft = chat.composer_draft()?;
			if !draft.focused || (draft.text.trim().is_empty() && !draft.has_attachments) {
				return None;
			}
		}
		Some(Self { turn, target: session.notice_id(pane.id)?, until, state })
	}

	fn showing(&self) -> bool {
		matches!(self.state, AttentionState::Working | AttentionState::Waiting)
	}

	fn step(&self, front: bool, now: f64, turn: Option<&LocalTurn>, state: AttentionState) -> Step {
		if turn != Some(&self.turn) || (!self.showing() && (!front || now >= self.until)) {
			Step::End
		} else if state == self.state {
			Step::Leave
		} else if matches!(state, AttentionState::Working | AttentionState::Waiting) {
			Step::Show
		} else {
			Step::End
		}
	}
}

#[cfg(any(target_env = "ohos", test))]
fn watch_submissions(app: &mut Tern) {
	use stencil_ui::{EventKind, Key, Modifiers};

	let body = app.ui.body();
	for kind in [EventKind::Click, EventKind::KeyDown] {
		app.ui.on_capture(body, kind, |doc, ev| {
			let keyboard = ev.kind == EventKind::KeyDown;
			if keyboard {
				if ev.key != Some(Key::Enter)
					|| ev.mods != Modifiers::default()
					|| !doc.has_class(ev.target, "tv-input")
					|| doc.node(ev.target).input().preedit().is_some()
				{
					return;
				}
			} else if doc
				.closest(ev.target, "[data-role='omp.composer.send']")
				.is_none_or(|button| doc.attr(button, "disabled").is_some())
			{
				return;
			}
			let Some(root) = doc.closest(ev.target, ".tn-pane") else {
				return;
			};
			// An unconfirmed send must not authorize a later turn in the same
			// chat.
			let until = doc.now + 10_000.0;
			crate::view::defer_tracked(doc, move |app| {
				let Some(pane) = app.session.focused() else {
					return;
				};
				if app.push.active != Some(true)
					|| !app.session.window_focused
					|| !app.session.settings.agents.live_activity
					|| app.stage.pane_root(pane.id) != Some(root)
					|| app.push.live.local.as_ref().is_some_and(LocalTask::showing)
				{
					return;
				}
				app.push.live.local = LocalTask::submitted(&app.session, pane, keyboard, until);
			});
		});
	}
}

#[cfg(any(target_env = "ohos", test))]
pub(super) fn local(app: &mut Tern) {
	const ID: &str = "current";
	let Some(front) = app.push.active else { return };
	if app.push.live.front.is_none() {
		watch_submissions(app);
	}
	let returned = app.push.live.front.replace(front) == Some(false) && front;
	let Some(task) = app.push.live.local.as_mut() else {
		return;
	};
	let session = &app.session;
	let pane = session
		.pane(task.turn.pane)
		.filter(|_| !returned && session.settings.agents.live_activity);
	let turn = pane.and_then(|p| LocalTurn::of(session, p));
	let state = AttentionState::of(pane.and_then(Pane::state));
	match task.step(front, app.ui.now, turn.as_ref(), state) {
		Step::Leave => {},
		Step::End => {
			if task.showing() {
				app.system.end_live_activity(ID, None, LiveActivityEnd::Now);
			}
			app.push.live.local = None;
		},
		Step::Show => {
			let payload = serde_json::json!({
				"target": task.target,
				"state": if state == AttentionState::Waiting { "waiting" } else { "working" },
				"create": !task.showing(),
			});
			task.state = state;
			app.system.live_activity(LiveActivity {
				id:      ID.into(),
				state:   payload.to_string(),
				alert:   false,
				stale_s: STALE_S,
			});
		},
	}
}

/// Shows, updates and ends the hosts' surfaces as [`step`] says, for every
/// grant held. An ended surface's update token is dead, and a surface
/// shown waiting lacks its buttons: the worker hears both with what is
/// wanted next.
pub(super) fn sync(app: &mut Tern) {
	if !app.system.live_activities() {
		// Nothing runs where the system has none.
		return;
	}
	#[cfg(any(target_env = "ohos", test))]
	if cfg!(target_env = "ohos") {
		if option_env!("STENCIL_OHOS_LIVE_EVENT") == Some("PROGRESS") {
			local(app);
		}
		return;
	}
	let asked = app.session.settings.agents.live_activity;
	let front = app.push.active;
	if app.push.live.front != front {
		app.push.live.front = front;
		app.push.live.marks.clear();
	}
	let clock = jiff::Timestamp::now();
	let at = u64::try_from(clock.as_second()).unwrap_or_default();
	let now_ms = u64::try_from(clock.as_millisecond()).unwrap_or_default();
	if asked {
		let session = &app.session;
		let remote = session
			.panes
			.iter()
			.filter(|pane| session.remote_host_of(pane.id).is_some())
			.map(|pane| (pane.id, standing(session, pane)));
		track(&mut app.push.live.stood, remote, at);
	} else {
		app.push.live.stood.clear();
	}
	for key in &app.push.keys {
		let grant = &key.grant;
		let address = app
			.push
			.held
			.as_ref()
			.and_then(|held| held.iter().find(|(of, _)| of == grant))
			.map(|(_, address)| address.as_str());
		let seen = app.push.seen.as_ref().zip(address);
		let conn = seen
			.and_then(|(seen, address)| seen.hosts.iter().find(|h| h.address == address))
			.and_then(|host| host.conn);
		let acked =
			seen.and_then(|(seen, address)| acknowledged(&seen.hosts, &app.push.pushing, address));
		let posts = acked.is_some_and(|acked| acked.activity);
		// What the host's agents do matters only where a surface may show.
		let host = address
			.filter(|_| posts && asked && front == Some(false))
			.and_then(|address| app.session.hosts().iter().find(|h| h.address() == address));
		let now = host
			.and_then(|host| activity::shown(&panes(&app.session, host.id, &app.push.live.stood, at)));
		let marks = &mut app.push.live.marks;
		let slot = marks.iter().position(|done| done.grant == *grant);
		let mark = slot
			.map(|slot| &marks[slot])
			.filter(|done| done.conn == conn)
			.map(|done| &done.mark);
		let did = match step(front, asked, posts, mark, now.as_ref()) {
			Step::Leave => continue,
			Step::Show => {
				let Some(shown) = now else {
					continue;
				};
				let seq = next_seq(app.push.live.seq, now_ms);
				match activity::content(&shown, &key.host, at, seq, &key.key, grant) {
					Ok(state) => {
						app.push.live.seq = seq;
						app.system.live_activity(LiveActivity {
							id: grant.clone(),
							state,
							alert: false,
							stale_s: STALE_S,
						});
						if shown.waiting > 0 {
							let asks = &mut app.push.live.asks;
							match asks.iter_mut().find(|(of, _)| of == grant) {
								Some((_, times)) => *times += 1,
								None => asks.push((grant.clone(), 1)),
							}
							app.push.fresh = true;
						}
						Mark::Shown(shown)
					},
					Err(error) => {
						tracing::warn!(%error, "cannot seal a live activity's state");
						continue;
					},
				}
			},
			Step::End => {
				app.system
					.end_live_activity(grant, None, LiveActivityEnd::Now);
				// Whatever token the gateway has for it, said since launch
				// or not, updates nothing any more.
				let tokens = &mut app.push.tokens;
				match tokens.iter_mut().find(|(of, _)| of == grant) {
					Some((_, None)) => {},
					Some((_, token)) => {
						*token = None;
						app.push.fresh = true;
					},
					None => {
						tokens.push((grant.clone(), None));
						app.push.fresh = true;
					},
				}
				Mark::Ended
			},
		};
		let done = Done { grant: grant.clone(), conn, mark: did };
		match slot {
			Some(slot) => marks[slot] = done,
			None => marks.push(done),
		}
	}
	let keys = &app.push.keys;
	let live = &mut app.push.live;
	live
		.marks
		.retain(|done| keys.iter().any(|key| key.grant == done.grant));
	live
		.asks
		.retain(|(of, _)| keys.iter().any(|key| key.grant == *of));
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::activity::Phase;

	#[test]
	fn local_view_uses_only_the_submitted_chat_and_does_not_restart_after_returning() {
		use crate::session::{hosts::HostState, tests::Played};

		let mut app =
			Tern::new(Session::new(crate::settings::Settings::default(), std::env::temp_dir(), true));
		let session = &mut app.session;
		session.set_wake(stencil_thread::Wake::Noop);
		session.settings.agents.live_activity = true;
		let host = session.stage_host("me@devbox").unwrap();
		session.set_host_state(host, HostState::Connected);
		session.new_space_on(host, None);
		let pane = session
			.panes
			.iter()
			.find(|p| host_of(p.id) == host)
			.unwrap()
			.id;
		let chat = crate::view::surface::omp_chat(serde_json::json!({"sendable":true}), Played);
		app.session.pane_mut(pane).unwrap().term = Some(chat);
		app.push.active = Some(true);
		local(&mut app);
		let submit = |app: &Tern| {
			LocalTask::submitted(
				&app.session,
				app.session.pane(pane).unwrap(),
				false,
				app.ui.now + 100.0,
			)
		};
		app.push.live.local = Some(submit(&app).unwrap());
		local(&mut app);
		assert!(app.system.shown_live_activities().is_empty());
		let report = |app: &mut Tern, status: &str| {
			let term = app.session.pane_mut(pane).unwrap().term.as_mut().unwrap();
			term
				.screen_mut()
				.feed(format!("\x1b]7501;state={status}:app=omp\x07").as_bytes());
			local(app);
		};
		let shown = |app: &Tern| {
			let activities = app.system.shown_live_activities();
			assert_eq!(activities.len(), 1);
			serde_json::from_str::<serde_json::Value>(&activities[0].state).unwrap()
		};
		let target = app.session.notice_id(pane).unwrap();
		report(&mut app, "working");
		assert_eq!(shown(&app), serde_json::json!({"target":target,"state":"working","create":true}));
		assert!(submit(&app).is_none());
		app.push.active = Some(false);
		report(&mut app, "blocked:kind=permission:msg=QWxsb3cgZWRpdD8=");
		assert_eq!(
			shown(&app),
			serde_json::json!({"target":target,"state":"waiting","create":false})
		);
		app.push.active = Some(true);
		local(&mut app);
		assert!(app.system.shown_live_activities().is_empty());
		app.push.active = Some(false);
		report(&mut app, "working");
		assert!(app.system.shown_live_activities().is_empty());
	}

	#[test]
	fn local_task_requires_a_fresh_foreground_submission_and_the_same_connected_turn() {
		use AttentionState::{Failed, Finished, Idle, Waiting, Working};
		let turn = LocalTurn {
			pane:       7,
			screen:     2,
			connection: 4,
			turns:      3,
			chat:       stencil_term::SurfaceId::new(1).unwrap(),
		};
		let mut task = LocalTask { turn, target: String::new(), until: 100.0, state: Idle };
		let same = Some(&task.turn);
		assert_eq!(task.step(true, 1.0, same, Idle), Step::Leave);
		assert_eq!(task.step(false, 2.0, same, Working), Step::End);
		assert_eq!(task.step(true, 100.0, same, Working), Step::End);
		assert_eq!(task.step(true, 3.0, same, Working), Step::Show);
		task.state = Working;
		assert_eq!(task.step(false, 101.0, same, Working), Step::Leave);
		assert_eq!(task.step(false, 102.0, same, Waiting), Step::Show);
		assert_eq!(task.step(false, 103.0, None, Working), Step::End);
		let reconnected = LocalTurn { connection: 5, ..task.turn };
		let next = LocalTurn { turns: 4, ..task.turn };
		assert_eq!(task.step(false, 104.0, Some(&reconnected), Working), Step::End);
		assert_eq!(task.step(true, 105.0, Some(&next), Working), Step::End);
		for state in [Idle, Finished, Failed] {
			assert_eq!(task.step(true, 106.0, same, state), Step::End);
		}
	}

	/// What a surface shows of `working` agents at work and `waiting` ones
	/// waiting, in `phase`.
	fn shows(phase: Phase, working: u32, waiting: u32) -> Shown {
		Shown {
			phase,
			working,
			waiting,
			since: 1_794_330_000,
			label: String::from("omp · api"),
			message: String::new(),
			title: String::new(),
			agents: Vec::new(),
			ask: None,
			done: None,
		}
	}

	#[test]
	fn in_front_or_with_live_activity_off_a_surface_ends_once() {
		let working = shows(Phase::Working, 1, 0);
		let shown = Mark::Shown(working.clone());
		assert_eq!(step(None, true, true, None, Some(&working)), Step::Leave, "no phase told yet");
		assert_eq!(step(None, false, true, Some(&shown), None), Step::Leave);

		// Back in front: whoever started it, the app or the host's push.
		assert_eq!(step(Some(true), true, true, Some(&shown), Some(&working)), Step::End);
		assert_eq!(step(Some(true), true, false, None, None), Step::End, "one a push started");
		assert_eq!(step(Some(true), true, true, Some(&Mark::Ended), Some(&working)), Step::Leave);

		// The setting off, in front or away.
		assert_eq!(step(Some(false), false, true, Some(&shown), Some(&working)), Step::End);
		assert_eq!(step(Some(false), false, false, None, None), Step::End);
		assert_eq!(step(Some(false), false, true, Some(&Mark::Ended), Some(&working)), Step::Leave);
		assert_eq!(step(Some(true), false, true, Some(&Mark::Ended), None), Step::Leave);
	}

	#[test]
	fn away_a_host_that_posts_gets_its_surface_while_an_agent_is_under_way() {
		let away = |posts, mark: Option<&Mark>, now: Option<&Shown>| {
			step(Some(false), true, posts, mark, now)
		};
		let working = shows(Phase::Working, 1, 0);
		let waiting = shows(Phase::Waiting, 1, 1);
		let finished = shows(Phase::Finished, 0, 0);
		let failed = shows(Phase::Failed, 0, 0);

		// It starts for an agent that works or waits, not for a turn that
		// ended before the user left.
		assert_eq!(away(true, None, Some(&working)), Step::Show);
		assert_eq!(away(true, None, Some(&waiting)), Step::Show);
		assert_eq!(away(true, None, Some(&finished)), Step::Leave);
		assert_eq!(away(true, None, Some(&failed)), Step::Leave);
		assert_eq!(away(true, None, None), Step::Leave, "nothing under way");

		// Shown, it follows every change, the final state included, and
		// ends when nothing is left to show.
		let shown = Mark::Shown(working.clone());
		assert_eq!(away(true, Some(&shown), Some(&working)), Step::Leave, "nothing changed");
		assert_eq!(away(true, Some(&shown), Some(&waiting)), Step::Show);
		assert_eq!(away(true, Some(&shown), Some(&finished)), Step::Show);
		let longer = Shown { message: String::from("Running tests"), ..working.clone() };
		assert_eq!(away(true, Some(&shown), Some(&longer)), Step::Show, "what it says changed");
		assert_eq!(away(true, Some(&shown), None), Step::End);

		// Ended while away, it comes back with the next agent.
		assert_eq!(away(true, Some(&Mark::Ended), None), Step::Leave);
		assert_eq!(away(true, Some(&Mark::Ended), Some(&finished)), Step::Leave);
		assert_eq!(away(true, Some(&Mark::Ended), Some(&working)), Step::Show);

		// A host that does not post is left alone, whatever was shown: not
		// attached, or it has not acknowledged on this connection.
		assert_eq!(away(false, None, Some(&working)), Step::Leave);
		assert_eq!(away(false, Some(&shown), Some(&waiting)), Step::Leave);
		assert_eq!(away(false, Some(&shown), None), Step::Leave, "its own push ends it");
	}

	#[test]
	fn a_seq_is_the_time_in_milliseconds_and_never_goes_back() {
		/// A moment, in Unix milliseconds.
		const T: u64 = 1_794_330_042_000;
		assert_eq!(next_seq(0, T), T);
		assert_eq!(next_seq(T, T + 250), T + 250);
		assert_eq!(next_seq(T + 250, T + 250), T + 251, "two states within a millisecond");
		assert_eq!(next_seq(T + 251, T - 60_000), T + 252, "the clock was set back");
		assert_eq!(next_seq(u64::MAX, 1), u64::MAX, "no wrap to a lower one");
	}

	#[test]
	fn a_pane_keeps_its_since_while_its_state_stays() {
		use AttentionState::{Idle, Waiting, Working};

		let since = |stood: &[Stood]| {
			stood
				.iter()
				.map(|known| (known.pane, known.state, known.since))
				.collect::<Vec<_>>()
		};
		let mut stood = Vec::new();
		track(&mut stood, [(1, Working), (2, Idle)].into_iter(), 100);
		assert_eq!(since(&stood), [(1, Working, 100), (2, Idle, 100)]);
		track(&mut stood, [(1, Working), (2, Working)].into_iter(), 130);
		assert_eq!(since(&stood), [(1, Working, 100), (2, Working, 130)], "the timer runs on");
		track(&mut stood, [(1, Waiting), (2, Working), (3, Idle)].into_iter(), 160);
		assert_eq!(since(&stood), [(1, Waiting, 160), (2, Working, 130), (3, Idle, 160)]);
		track(&mut stood, [(2, Working)].into_iter(), 190);
		assert_eq!(since(&stood), [(2, Working, 130)], "closed panes are dropped");
		// A pane back in a state it left starts over.
		track(&mut stood, [(2, Idle)].into_iter(), 200);
		track(&mut stood, [(2, Working)].into_iter(), 230);
		assert_eq!(since(&stood), [(2, Working, 230)]);
	}
}
