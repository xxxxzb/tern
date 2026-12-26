use std::{io, path::Path};

use serde::{Deserialize, Serialize};
use stencil_hash::stable_hash;

use super::{
	Pane, Session,
	hosts::{Host, HostState, host_of, native, tagged},
};
use crate::{attention, needs::Group};

const NOTICE: &str = "pane:ohos:";
const WAIT_MS: f64 = 60_000.0;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Position {
	host:   u64,
	window: u64,
	space:  u64,
	key:    u64,
	tab:    u64,
	pane:   u64,
}

impl Position {
	fn of(s: &Session, pane: u64) -> Option<Self> {
		let host = s.remote_host_of(pane)?;
		let tab = s.pane_tab(pane)?;
		let space = s.space_of(tab.space)?;
		if host_of(tab.id) != host.id || host_of(space.id) != host.id || space.key.is_empty() {
			return None;
		}
		Some(Self {
			host:   host_key(host),
			window: stable_hash(s.host_window(host.id).as_bytes()),
			space:  native(space.id),
			key:    stable_hash(space.key.as_bytes()),
			tab:    native(tab.id),
			pane:   native(pane),
		})
	}

	fn resolve(self, s: &Session, filter: Option<Kind>) -> Landing {
		let mut hosts = s
			.hosts()
			.iter()
			.filter(|h| !h.is_local() && host_key(h) == self.host);
		let Some(host) = hosts.next() else {
			return Landing::List;
		};
		if hosts.next().is_some() {
			return Landing::List;
		}
		if connecting(host) || (host.link.state == HostState::Connected && s.host_arriving(host.id)) {
			return Landing::Wait;
		}
		let id = tagged(host.id, self.pane);
		let Some(pane) = s.pane(id) else {
			return Landing::List;
		};
		if host.link.state != HostState::Connected || Self::of(s, id) != Some(self) {
			return Landing::List;
		}
		if filter.is_some_and(|kind| !kind.matches(pane)) {
			return Landing::List;
		}
		Landing::Pane(id)
	}
}

fn host_key(host: &Host) -> u64 {
	stable_hash(host.address().as_bytes())
}

fn connecting(host: &Host) -> bool {
	matches!(
		host.link.state,
		HostState::Connecting
			| HostState::Resuming
			| HostState::Reconnecting { .. }
			| HostState::Stalled
	)
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
	Attention,
	Terminal,
	Agent,
}

impl Kind {
	fn matches(self, pane: &Pane) -> bool {
		match self {
			Self::Attention => {
				pane.alive()
					&& !pane.hibernated
					&& pane.term.as_ref().is_some_and(|term| {
						let prompt = attention::prompt(term.screen(), "");
						let blocker = pane
							.status()
							.filter(|record| record.state == stencil_term::status::State::Blocked)
							.and_then(|record| record.blocker);
						Group::of(prompt.map(|p| p.kind), blocker) == Group::Approvals
					})
			},
			Self::Terminal => {
				pane.body.is_program()
					&& pane.plugin.is_none()
					&& !pane.is_agent()
					&& pane.alive()
					&& !pane.hibernated
			},
			Self::Agent => {
				pane.is_agent() && (pane.alive() || pane.hibernated || pane.ended.is_some())
			},
		}
	}

	fn find(self, s: &Session) -> Landing {
		let mut waiting = s.hosts().iter().any(|h| !h.is_local() && connecting(h));
		let found = s
			.panes
			.iter()
			.filter(|p| {
				let Some(host) = s.remote_host_of(p.id) else {
					return false;
				};
				if host.link.state != HostState::Connected {
					return false;
				}
				if s.host_arriving(host.id) {
					waiting = true;
					return false;
				}
				if matches!(self, Self::Attention)
					&& let Some(client) = host.link.client()
				{
					let id = native(p.id);
					if client.screen_waits(id) {
						waiting = true;
						return false;
					}
					if !client.in_sync(id) {
						return false;
					}
				}
				self.matches(p) && Position::of(s, p.id).is_some()
			})
			.max_by_key(|p| s.focus_recency(p.id));
		match found {
			Some(p) => Landing::Pane(p.id),
			None if waiting => Landing::Wait,
			None => Landing::List,
		}
	}
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
struct History {
	current:  Option<Position>,
	terminal: Option<Position>,
	agent:    Option<Position>,
}

impl History {
	fn read(path: &Path) -> Self {
		std::fs::read(path)
			.ok()
			.and_then(|data| serde_json::from_slice(&data).ok())
			.unwrap_or_default()
	}

	fn write(&self, path: &Path) -> io::Result<()> {
		if let Some(dir) = path.parent() {
			std::fs::create_dir_all(dir)?;
		}
		let tmp = path.with_extension("tmp");
		std::fs::write(&tmp, serde_json::to_vec(self)?)?;
		std::fs::rename(tmp, path)
	}

	fn recent(self, kind: Kind) -> Option<Position> {
		match kind {
			Kind::Terminal => self.terminal,
			Kind::Agent => self.agent,
			Kind::Attention => None,
		}
	}
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum Route {
	#[default]
	Startup,
	Exact(Position),
	Shortcut(Kind),
	Inbox,
	List,
	Browsing,
	Idle,
}

impl Route {
	pub(crate) fn notification(id: &str) -> Option<Self> {
		if !id.starts_with("pane:") {
			return None;
		}
		Some(
			id.strip_prefix(NOTICE)
				.and_then(|s| serde_json::from_str(s).ok())
				.map_or(Self::List, Self::Exact),
		)
	}
}

#[derive(Default)]
pub(super) struct Routes {
	history:  History,
	route:    Route,
	deadline: Option<f64>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Landing {
	Wait,
	Inbox,
	Pane(u64),
	List,
}

impl Session {
	pub(crate) fn notice_id(&self, pane: u64) -> Option<String> {
		let position = Position::of(self, pane)?;
		Some(format!("{NOTICE}{}", serde_json::to_string(&position).ok()?))
	}

	pub(super) fn restore_routes(&mut self, dir: &Path) {
		let routes = &mut self.attached.routes;
		routes.history = History::read(&dir.join("last-session.json"));
		if let Route::Startup = routes.route
			&& let Some(position) = routes.history.current
		{
			routes.route = Route::Exact(position);
		}
	}

	pub(super) fn default_route(&self) -> bool {
		matches!(self.attached.routes.route, Route::Startup)
	}

	pub(crate) fn request_route(&mut self, route: Route) {
		self.attached.routes.route = route;
		self.attached.routes.deadline = None;
	}

	pub(super) fn remember_route(&mut self, dir: &Path) {
		let routes = &self.attached.routes;
		match routes.route {
			Route::Idle => {},
			Route::Startup if !self.hosts().iter().any(|h| h.show.is_some()) => {},
			_ => return,
		}
		let Some(focus) = self.tab().and_then(|t| self.pane(t.focus)) else {
			return;
		};
		if !self
			.remote_host_of(focus.id)
			.is_some_and(|h| h.link.state == HostState::Connected)
		{
			return;
		}
		let Some(position) = Position::of(self, focus.id) else {
			return;
		};
		let mut next = routes.history;
		next.current = Some(position);
		// The host list identifies terminals and agents. A pull host reports
		// screen_due for every running pane, even after its screen arrived.
		if !self.host_arriving(host_of(focus.id)) {
			if Kind::Agent.matches(focus) {
				next.agent = Some(position);
			} else if Kind::Terminal.matches(focus) {
				next.terminal = Some(position);
			}
		}
		if next != routes.history {
			self.attached.routes.history = next;
			if let Err(error) = next.write(&dir.join("last-session.json")) {
				tracing::warn!(%error, "cannot remember the remote session");
			}
		}
	}

	pub(crate) fn follow_route(&mut self, now: f64) -> Option<Landing> {
		let routes = &self.attached.routes;
		let expired = routes.deadline.is_some_and(|end| now >= end);
		let mut result = match routes.route {
			Route::Startup | Route::Idle | Route::Browsing => return None,
			_ if expired => Landing::List,
			Route::Exact(position) => position.resolve(self, None),
			Route::Inbox => Landing::Inbox,
			Route::Shortcut(kind) => match routes.history.recent(kind) {
				Some(position) => position.resolve(self, Some(kind)),
				None => kind.find(self),
			},
			Route::List => Landing::List,
		};
		if !expired
			&& result == Landing::List
			&& self.current_host() == super::hosts::LOCAL
			&& self.arriving().is_some()
		{
			self.attached.routes.route = Route::List;
			result = Landing::Wait;
		}
		if result == Landing::Wait {
			self.attached.routes.deadline.get_or_insert(now + WAIT_MS);
		} else {
			self.request_route(if result == Landing::List {
				Route::Browsing
			} else {
				Route::Idle
			});
		}
		Some(result)
	}

	pub(crate) fn route_deadline(&self) -> Option<f64> {
		self.attached.routes.deadline
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::settings::Settings;

	fn session() -> Session {
		Session::new(Settings::default(), std::env::temp_dir(), true)
	}

	#[test]
	fn a_task_summary_opens_the_inbox_once_without_picking_an_approval() {
		let mut s = session();
		s.request_route(Route::Inbox);
		assert_eq!(s.follow_route(0.0), Some(Landing::Inbox));
		assert_eq!(s.follow_route(1.0), None);
	}

	fn remote(s: &mut Session, address: &str, key: &str) -> u64 {
		let host = s.stage_host(address).unwrap();
		s.new_space_on(host, Some("same name".into()));
		s.spaces.last_mut().unwrap().key = key.into();
		s.set_host_state(host, HostState::Connected);
		s.focus_id().unwrap()
	}

	fn click(s: &mut Session, id: &str) {
		s.request_route(Route::notification(id).unwrap());
	}

	#[test]
	fn running_pull_panes_do_not_delay_shortcuts_until_the_timeout() {
		use crate::daemon::{
			client,
			identity::Identity,
			wire::{PULL_LEVEL, Reply},
		};

		let mut s = session();
		let terminal = remote(&mut s, "me@alpha", "a");
		let (client, _requests) = client::recording(PULL_LEVEL, None);
		client.hear(Reply::Panes { epoch: 1, panes: vec![native(terminal)] });
		s.host_mut(host_of(terminal))
			.unwrap()
			.link
			.attach(client, Identity::local());
		assert!(s.screen_due(terminal));
		s.request_route(Route::Shortcut(Kind::Terminal));
		assert_eq!(s.follow_route(0.0), Some(Landing::Pane(terminal)));
		s.request_route(Route::Shortcut(Kind::Attention));
		assert_eq!(s.follow_route(1.0), Some(Landing::List));
		s.request_route(Route::Shortcut(Kind::Agent));
		assert_eq!(s.follow_route(2.0), Some(Landing::List));
	}

	#[test]
	fn restart_finds_the_same_tab_after_host_slots_change_and_keeps_each_recent_kind() {
		let dir = tempfile::tempdir().unwrap();
		let mut first = session();
		let terminal = remote(&mut first, "me@alpha", "a");
		first.request_route(Route::Idle);
		first.remember_route(dir.path());
		first.new_tab();
		let agent = first.focus_id().unwrap();
		first.pane_mut(agent).unwrap().agent.command = Some("private command".into());
		first.remember_route(dir.path());
		let saved: serde_json::Value =
			serde_json::from_slice(&std::fs::read(dir.path().join("last-session.json")).unwrap())
				.unwrap();
		for position in saved.as_object().unwrap().values() {
			assert!(
				position
					.as_object()
					.unwrap()
					.values()
					.all(serde_json::Value::is_u64)
			);
		}
		let mut next = session();
		remote(&mut next, "me@beta", "b");
		let second_terminal = remote(&mut next, "me@alpha", "a");
		assert_ne!(terminal, second_terminal);
		next.new_tab();
		let second_agent = next.focus_id().unwrap();
		next.pane_mut(second_agent).unwrap().agent.command = Some("omp".into());
		next.focus(second_terminal);
		next.restore_routes(dir.path());
		assert!(!next.default_route());
		assert_eq!(next.follow_route(1.0), Some(Landing::Pane(second_agent)));
		assert_eq!(next.follow_route(2.0), None);
		next.request_route(Route::Shortcut(Kind::Terminal));
		assert_eq!(next.follow_route(3.0), Some(Landing::Pane(second_terminal)));
		next.request_route(Route::Shortcut(Kind::Agent));
		assert_eq!(next.follow_route(4.0), Some(Landing::Pane(second_agent)));
		next.pane_mut(second_agent).unwrap().agent.command = None;
		next.request_route(Route::Shortcut(Kind::Agent));
		assert_eq!(next.follow_route(5.0), Some(Landing::List));
	}

	#[test]
	fn click_before_loading_history_beats_restore_and_only_waits_for_its_own_host() {
		let dir = tempfile::tempdir().unwrap();
		let mut first = session();
		let target = remote(&mut first, "me@alpha", "a");
		let id = first.notice_id(target).unwrap();
		remote(&mut first, "me@beta", "b");
		first.request_route(Route::Idle);
		first.remember_route(dir.path());
		let mut next = session();
		click(&mut next, &id);
		next.restore_routes(dir.path());
		let other = remote(&mut next, "me@beta", "b");
		let actual = remote(&mut next, "me@alpha", "a");
		next.set_host_state(host_of(actual), HostState::Connecting);
		next.focus(other);
		assert_eq!(next.follow_route(0.0), Some(Landing::Wait));
		next.remember_route(dir.path());
		next.set_host_state(host_of(other), HostState::Connecting);
		next.set_host_state(host_of(actual), HostState::Connected);
		assert_eq!(next.follow_route(20_000.0), Some(Landing::Pane(actual)));
		assert_eq!(next.follow_route(20_001.0), None);
	}

	#[test]
	fn old_ids_reused_on_a_different_host_window_or_session_cannot_redirect_a_click() {
		let mut first = session();
		let target = remote(&mut first, "me@alpha", "a");
		let id = first.notice_id(target).unwrap();
		for (address, key, window) in
			[("me@beta", "a", ""), ("me@alpha", "b", ""), ("me@alpha", "a", "different")]
		{
			let mut s = session();
			s.set_window_key(window.into());
			assert_eq!(remote(&mut s, address, key), target);
			click(&mut s, &id);
			assert_eq!(s.follow_route(0.0), Some(Landing::List));
		}
		first.new_tab();
		first.drop_tab(first.tab_of(target).unwrap());
		click(&mut first, &id);
		assert_eq!(first.follow_route(0.0), Some(Landing::List));
		for invalid in ["pane:12", "pane:ohos:{}", "pane:ohos:allow-once"] {
			click(&mut first, invalid);
			assert_eq!(first.follow_route(0.0), Some(Landing::List));
		}
	}

	#[test]
	fn expired_or_cancelled_click_never_follows_a_late_connection() {
		let mut s = session();
		let pane = remote(&mut s, "me@alpha", "a");
		let id = s.notice_id(pane).unwrap();
		s.set_host_state(host_of(pane), HostState::Connecting);
		click(&mut s, &id);
		assert_eq!(s.follow_route(1.0), Some(Landing::Wait));
		s.request_route(Route::Idle);
		s.set_host_state(host_of(pane), HostState::Connected);
		assert_eq!(s.follow_route(2.0), None);
		s.set_host_state(host_of(pane), HostState::Connecting);
		click(&mut s, &id);
		assert_eq!(s.follow_route(3.0), Some(Landing::Wait));
		s.set_host_state(host_of(pane), HostState::Connected);
		assert_eq!(s.follow_route(70_000.0), Some(Landing::List));
		assert_eq!(s.follow_route(70_001.0), None);
	}
}
