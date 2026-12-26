use stencil_input::Held;

use super::{Host, Message, post};
use crate::{App, Event, Key, Keymap, conventions, menu, mobile};

#[unsafe(no_mangle)]
extern "C" fn stencil_ohos_key(code: i32, down: bool, modifiers: u64, caps: bool) -> bool {
	let held = Held {
		ctrl:  modifiers & 1 != 0,
		shift: modifiers & 2 != 0,
		alt:   modifiers & 4 != 0,
		meta:  false,
	};
	let key = match code {
		2000..=2009 => Key::Char(char::from(b'0' + (code - 2000) as u8)),
		2012 => Key::Up,
		2013 => Key::Down,
		2014 => Key::Left,
		2015 => Key::Right,
		2017..=2042 => Key::Char(char::from(b'a' + (code - 2017) as u8)),
		2043 => Key::Char(','),
		2044 => Key::Char('.'),
		2049 => Key::Tab,
		2050 => Key::Space,
		2054 | 2119 => Key::Enter,
		2055 => Key::Backspace,
		2056..=2064 => Key::Char(char::from(b"`-=[]\\;'/"[(code - 2056) as usize])),
		2068 => Key::PageUp,
		2069 => Key::PageDown,
		2070 => Key::Escape,
		2071 => Key::Delete,
		2081 => Key::Home,
		2082 => Key::End,
		2083 => Key::Other(crate::Code::Insert),
		2090..=2101 => Key::F((code - 2089) as u8),
		_ => return false,
	};
	post(Message::Key(key, down, held, caps));
	true
}

pub(super) fn command(command: menu::Command) -> Option<Event> {
	match command {
		menu::Command::Id(id) => Some(Event::Menu(id)),
		menu::Command::Role(role) => mobile::edit_role(role).map(Event::Command),
	}
}

pub(super) fn dispatch(
	app: &mut impl App,
	host: &mut Host,
	key: Key,
	down: bool,
	held: Held,
	caps: bool,
) {
	let (code, unshifted) = key.us_physical();
	let letter = unshifted.is_some_and(|ch| ch.is_ascii_alphabetic());
	let typed = if held.shift ^ (letter && caps) {
		code.us_shifted()
	} else {
		code.us_char()
	};
	let unshifted = if held.shift || caps { None } else { unshifted };
	let key = match (key, typed) {
		(Key::Char(_), Some(c)) => Key::Char(c),
		_ => key,
	};
	let chars = typed
		.or_else(|| conventions::named_characters(key))
		.map_or_default(String::from);
	let mods = held.modifiers(Keymap::Pc);
	let consumed =
		app.event(host, Event::Key { key, code, unshifted, chars, mods, down, repeat: false });
	if down && !consumed {
		let chord = crate::input::latin_key(key, code);
		let accelerator = menu::find_accelerator(&host.menu, chord, mods, Keymap::Pc).cloned();
		let _ = mobile::fallback(chord, held, typed, host.editing, accelerator, |event| {
			app.event(host, event)
		});
	}
}
