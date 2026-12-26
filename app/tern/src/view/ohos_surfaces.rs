use stencil_term::status::State;

#[cfg(target_env = "ohos")]
use super::Tern;
use crate::session::{
	Alert, Pane, Session,
	hosts::{HostState, native},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Task {
	#[default]
	Unknown,
	Idle,
	Running,
	Waiting,
	Failed,
	Finished,
}

impl Task {
	fn of(pane: &Pane) -> Self {
		if pane.error.is_some()
			|| pane.agent.error.is_some()
			|| pane.exited.is_some_and(|code| code != 0)
		{
			return Self::Failed;
		}
		if pane.exited.is_some() {
			return Self::Finished;
		}
		match pane.state() {
			Some(State::Blocked) => Self::Waiting,
			Some(State::Working) => Self::Running,
			Some(State::Error) => Self::Failed,
			Some(State::Done) => Self::Finished,
			state @ (Some(State::Idle) | None) => match pane.signals.alert {
				Some(Alert::Waiting | Alert::Bell) => Self::Waiting,
				_ if pane.commands.running.is_some() && !pane.commands.reports && !pane.is_agent() => {
					Self::Running
				},
				Some(Alert::Failed) => Self::Failed,
				Some(Alert::Done(code) | Alert::Exited(code)) if code != 0 => Self::Failed,
				Some(Alert::Done(_) | Alert::Exited(_) | Alert::Finished) => Self::Finished,
				None if pane.term.is_some() && (state.is_some() || !pane.is_agent()) => Self::Idle,
				None => Self::Unknown,
			},
		}
	}

	const fn wire(self) -> &'static str {
		match self {
			Self::Unknown => "unknown",
			Self::Idle => "idle",
			Self::Running => "running",
			Self::Waiting => "waiting",
			Self::Failed => "failed",
			Self::Finished => "finished",
		}
	}
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Summary {
	connection:   &'static str,
	attention:    usize,
	running:      usize,
	finished:     usize,
	current:      Task,
	#[cfg(target_env = "ohos")]
	refresh_slot: u64,
}

impl Summary {
	fn read(session: &Session) -> Self {
		let mut summary = Self::default();
		let mut connected = false;
		let mut missing = false;
		let mut unknown = false;
		for host in session.hosts().iter().filter(|h| !h.is_local()) {
			if host.link.state == HostState::Connected {
				connected = true;
				unknown |= session.host_arriving(host.id);
			} else {
				missing = true;
			}
		}
		summary.connection = match (connected, missing) {
			(false, false) => "unpaired",
			(false, true) => "offline",
			(true, true) => "partial",
			(true, false) => "online",
		};
		let focus = session.focus_id();
		let mut known = false;
		for pane in &session.panes {
			if !pane.body.is_program() || pane.hibernated {
				continue;
			}
			let Some(host) = session.remote_host_of(pane.id) else {
				continue;
			};
			if host.link.state != HostState::Connected || session.host_arriving(host.id) {
				continue;
			}
			if pane.alive()
				&& host.link.client().is_some_and(|client| {
					let id = native(pane.id);
					!client.in_sync(id) || client.screen_waits(id)
				}) {
				unknown = true;
				continue;
			}
			let task = Task::of(pane);
			known |= task != Task::Unknown;
			unknown |= task == Task::Unknown;
			if focus == Some(pane.id) {
				summary.current = task;
			}
			match task {
				Task::Waiting | Task::Failed => summary.attention += 1,
				Task::Running => summary.running += 1,
				Task::Finished => summary.finished += 1,
				Task::Unknown | Task::Idle => {},
			}
		}
		if unknown {
			summary.connection = if known { "partial" } else { "pending" };
		}
		summary
	}
}

#[cfg(target_env = "ohos")]
pub(super) fn sync(app: &mut Tern) {
	let mut next = Summary::read(&app.session);
	// Renew unchanged counts on normal renders without waking a sleeping client.
	next.refresh_slot = (app.ui.now / 600_000.0) as u64;
	if app.ohos_summary != next
		&& stencil_platform::ohos::update_task_status(
			next.connection,
			next.attention,
			next.running,
			next.finished,
			next.current.wire(),
		)
		.is_ok()
	{
		app.ohos_summary = next;
	}
}

#[cfg(target_env = "ohos")]
pub(super) fn can_float(session: &Session) -> bool {
	option_env!("TERN_OHOS_FLOAT_VIEW") == Some("1")
		&& session.focused().is_some_and(|pane| pane.body.is_program())
}

#[cfg(target_env = "ohos")]
pub(super) fn show(app: &mut Tern) {
	app.stage.reclaim_terms(&mut app.session);
	sync(app);
	let ball = app.session.settings.agents.floating_ball;
	if let Err(error) = stencil_platform::ohos::show_float_view(ball) {
		tracing::warn!(%error, "Float view unavailable");
	}
}

#[cfg(all(test, native))]
mod tests {
	use super::*;

	#[test]
	fn attaching_a_host_does_not_republish_alerts_before_its_screen_arrives() {
		use crate::daemon::{
			client::{self, Welcome},
			identity::Identity,
			wire,
		};

		let mut session = Session::new(crate::settings::Settings::default(), "/tmp".into(), true);
		let (client, _requests) = client::recording(wire::VERSION, None);
		let welcome = Welcome {
			ids:      1 << 20,
			layout:   None,
			identity: Identity::local(),
			conn:     1,
			build:    None,
			version:  wire::VERSION,
			plugins:  None,
			window:   None,
		};
		let host = session
			.attach_client("me@desk", client, welcome)
			.expect("attach");
		session.new_space_on(host, None);
		let pane = session.focus_id().expect("remote pane");
		session.record(pane, Alert::Waiting, "private question".into());
		let waiting = Summary::read(&session);
		assert_eq!(waiting.connection, "pending");
		assert_eq!(waiting.attention, 0);
		assert_eq!(waiting.current, Task::Unknown);

		let other = session.stage_host("me@other").expect("stage host");
		session.new_space_on(other, None);
		session.set_host_state(other, HostState::Connected);
		session.record(session.focus_id().unwrap(), Alert::Done(0), "command".into());
		let partial = Summary::read(&session);
		assert_eq!(partial.connection, "partial");
		assert_eq!((partial.attention, partial.finished), (0, 1));
	}

	#[test]
	fn counts_programs_once_and_drops_stale_host_state() {
		let mut session = Session::new(crate::settings::Settings::default(), "/tmp".into(), true);
		assert_eq!(Summary::read(&session).connection, "unpaired");
		let host = session.stage_host("me@desk").expect("stage host");
		session.new_space_on(host, None);
		let pane = session.focus_id().expect("remote pane");
		session.record(pane, Alert::Bell, "bell".into());
		session.record(pane, Alert::Waiting, "private question".into());
		assert_eq!(Summary::read(&session).attention, 0);
		session.set_host_state(host, HostState::Connected);
		let waiting = Summary::read(&session);
		assert_eq!(waiting.attention, 1);
		assert_eq!(waiting.current.wire(), "waiting");

		session.new_tab();
		let second = session.focus_id().expect("second pane");
		session.record(second, Alert::Done(0), "command".into());
		let done = Summary::read(&session);
		assert_eq!((done.attention, done.finished), (1, 1));
		assert_eq!(done.current.wire(), "finished");
		session.clear_alert(pane);
		assert_eq!(Summary::read(&session).attention, 0);

		session.set_host_state(host, HostState::Stalled);
		let lost = Summary::read(&session);
		assert_eq!(lost.connection, "offline");
		assert_eq!(lost.current.wire(), "unknown");
		assert_eq!(lost.finished, 0);
	}
}
