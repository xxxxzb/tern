use super::{Tern, inbox, menus, palette, phone, phone_hosts, phone_sheet, prefs, scan};
use crate::session::routes::{Kind, Landing, Route};

pub(super) fn open_url(app: &mut Tern, url: &str) -> bool {
	let kind = match url {
		"tern-internal://attention" => Kind::Attention,
		"tern-internal://terminal" => Kind::Terminal,
		"tern-internal://agent" => Kind::Agent,
		"tern-internal://inbox" => {
			app.session.request_route(Route::Inbox);
			return true;
		},
		"tern-internal://scan" => {
			scan::open(app);
			return true;
		},
		_ => return url.starts_with("tern-internal:"),
	};
	app.session.request_route(Route::Shortcut(kind));
	true
}

pub(super) fn follow(app: &mut Tern) {
	if !app.session.local_settled() {
		return;
	}
	let Some(landing) = app.session.follow_route(app.ui.now) else {
		return;
	};
	if landing == Landing::Wait {
		if let Some(end) = app.session.route_deadline() {
			app.ui.wake_at(end);
		}
		return;
	}
	menus::close(app);
	palette::close(app);
	if prefs::is_open(app) {
		prefs::close(app);
	}
	if inbox::is_open(app) {
		inbox::close(app);
	}
	if phone_sheet::is_open(app) {
		phone_sheet::close(app);
	}
	phone_hosts::close(app);
	match landing {
		Landing::Inbox => {
			phone::close(app);
			inbox::open(app, inbox::Select::First);
		},
		Landing::Pane(id) => {
			phone::close(app);
			app.session.focus(id);
		},
		Landing::List if phone::greets(app) => {},
		Landing::List if phone::on(app) => phone::open(app),
		Landing::List => palette::open_scope(app, palette::Scope::Sessions),
		Landing::Wait => return,
	}
	app.render();
}
