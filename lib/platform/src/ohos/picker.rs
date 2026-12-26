//! System document and photo pickers. ArkTS lends open files for one callback.

use std::{
	ffi::{CStr, c_char},
	fs::File,
	io::{self, Read},
	os::fd::BorrowedFd,
};

use stencil_filetype::FileType;
use stencil_thread::{Qos, blocking};

use crate::{Blob, DialogId, DialogResult, Event, OpenDialog, Pick, PickSource};

const MAX_FILES: usize = 100;
const MAX_BATCH_BYTES: usize = 128 * 1024 * 1024;

impl super::Host {
	/// Opens the system picker and answers with in-memory blobs.
	pub fn open_dialog(&mut self, dialog: &OpenDialog) -> DialogId {
		let id = DialogId::next();
		if dialog.source == PickSource::Files && dialog.pick == Pick::Directories {
			tracing::warn!("HarmonyOS cannot pick directories as attachments");
			answer(id, Vec::new());
			return id;
		}
		let source = match dialog.source {
			PickSource::Files => "files",
			PickSource::Photos | PickSource::Camera => "photos",
		};
		let limit = if dialog.multiple && dialog.source != PickSource::Camera {
			MAX_FILES
		} else {
			1
		};
		let suffixes = suffix_filter(dialog);
		let args: [&str; 4] = [&id.0.to_string(), source, &limit.to_string(), &suffixes];
		if let Err(error) = super::services::request("pick", &args) {
			tracing::warn!(%error, "failed to open HarmonyOS picker");
			answer(id, Vec::new());
		}
		id
	}
}

fn suffix_filter(dialog: &OpenDialog) -> String {
	let mut suffixes = String::new();
	for extension in dialog.filters.iter().flat_map(|filter| &filter.extensions) {
		let extension = extension.trim_start_matches('.');
		if extension.is_empty() || extension.contains(['*', '|', ',', '/', '\\', '\0']) {
			return String::new();
		}
		if !suffixes.is_empty() {
			suffixes.push(',');
		}
		suffixes.push('.');
		suffixes.push_str(extension);
		if suffixes.len() > 100 {
			return String::new();
		}
	}
	suffixes
}

pub(super) fn answer(id: DialogId, blobs: Vec<Blob>) {
	super::send_event(Event::Dialog { id, result: DialogResult::Open { files: Vec::new(), blobs } });
}

fn finish(id: DialogId, blobs: Vec<Blob>) {
	if super::services::finish_read(id) {
		answer(id, blobs);
	}
}

#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_picked(
	id: u64,
	names: *const *const c_char,
	fds: *const i32,
	len: usize,
) {
	let id = DialogId(id);
	if !super::services::begin_read(id) {
		return;
	}
	if len == 0 || len > MAX_FILES || names.is_null() || fds.is_null() {
		finish(id, Vec::new());
		return;
	}
	// SAFETY: the bridge lends two arrays of len entries until this callback
	// returns.
	let (names, fds) =
		unsafe { (std::slice::from_raw_parts(names, len), std::slice::from_raw_parts(fds, len)) };
	let mut files = Vec::with_capacity(len);
	for (&name, &fd) in names.iter().zip(fds) {
		if name.is_null() || fd < 0 {
			continue;
		}
		// SAFETY: the bridge supplies NUL-terminated names and holds each file
		// open while we copy the name and duplicate the descriptor.
		let (name, fd) = unsafe { (CStr::from_ptr(name), BorrowedFd::borrow_raw(fd)) };
		let name = name.to_string_lossy();
		let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
		if matches!(name, "" | "." | "..") || name.len() > 1024 {
			continue;
		}
		match fd.try_clone_to_owned() {
			Ok(fd) => files.push((name.to_owned(), File::from(fd))),
			Err(error) => tracing::warn!(%error, "failed to duplicate a picked file"),
		}
	}
	if let Err(error) = blocking::run(Qos::User, move || {
		let mut remaining = MAX_BATCH_BYTES;
		let mut blobs = Vec::with_capacity(files.len());
		for (name, file) in files {
			match read_blob(name, file, remaining) {
				Ok(blob) => {
					remaining -= blob.bytes.len();
					blobs.push(blob);
				},
				Err(error) => tracing::warn!(%error, "failed to read a picked file"),
			}
		}
		finish(id, blobs);
	}) {
		tracing::warn!(%error, "failed to schedule picker read");
		finish(id, Vec::new());
	}
}

fn read_blob(name: String, file: File, remaining: usize) -> io::Result<Blob> {
	let mut bytes = Vec::new();
	if file
		.metadata()
		.is_ok_and(|meta| meta.len() > remaining as u64)
		|| file.take(remaining as u64 + 1).read_to_end(&mut bytes)? > remaining
	{
		return Err(io::Error::new(io::ErrorKind::FileTooLarge, "picker batch exceeds 128 MiB"));
	}
	let mime = FileType::sniff(&bytes)
		.or_else(|| FileType::from_name(name.as_bytes()))
		.map_or("", FileType::mime);
	Ok(Blob { name, mime: mime.to_owned(), bytes: bytes.into() })
}
