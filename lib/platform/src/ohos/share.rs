//! One private Share Kit copy, from the borrowed input file to the chooser.

use std::{
	fs::{self, File},
	io::{self, Read, Write},
	path::{Path, PathBuf},
	sync::atomic::{AtomicU64, Ordering},
	time::{Duration, SystemTime},
};

use parking_lot::Mutex;
use stencil_filetype::clipboard::{CHAT_PICTURES, supports_picture};
use stencil_image::{Format, Limits};
use stencil_os::fs::{open_no_follow, private_dirs, private_files};

const MAX_BYTES: u64 = 16 << 20;
const LIMITS: Limits = Limits { side: 16384, pixels: 16_777_216 };
const LIFETIME: Duration = Duration::from_secs(600);

enum Inbox {
	Empty,
	Reading,
	Waiting { path: PathBuf, created: SystemTime },
}

static INBOX: Mutex<Inbox> = Mutex::new(Inbox::Empty);

impl Inbox {
	fn begin(&mut self, now: SystemTime) -> bool {
		let _ = self.expire(now);
		if !matches!(self, Self::Empty) {
			return false;
		}
		*self = Self::Reading;
		true
	}

	fn expire(&mut self, now: SystemTime) -> Option<Duration> {
		let Self::Waiting { path, created } = self else {
			return None;
		};
		let left = now
			.duration_since(*created)
			.ok()
			.and_then(|age| LIFETIME.checked_sub(age));
		if let Some(left) = left.filter(|d| !d.is_zero()) {
			return Some(left);
		}
		remove(path);
		*self = Self::Empty;
		None
	}

	fn remaining(&mut self, paths: &[PathBuf], now: SystemTime) -> Option<Duration> {
		if !matches!(self, Self::Waiting { path, .. } if paths == std::slice::from_ref(path)) {
			return None;
		}
		self.expire(now)
	}

	fn discard(&mut self, paths: &[PathBuf]) {
		if let Self::Waiting { path, .. } = self
			&& paths == std::slice::from_ref(path)
		{
			remove(path);
			*self = Self::Empty;
		}
	}
}

/// Remaining lifetime of this chooser's image, including time spent suspended.
pub fn remaining(paths: &[PathBuf]) -> Option<Duration> {
	INBOX.lock().remaining(paths, SystemTime::now())
}

/// Releases only the copy offered to this chooser.
pub fn discard(paths: &[PathBuf]) {
	INBOX.lock().discard(paths);
}

fn remove(path: &Path) {
	if let Err(error) = fs::remove_file(path)
		&& error.kind() != io::ErrorKind::NotFound
	{
		tracing::warn!(%error, "cannot clear shared image");
	}
}

fn directory(cache: &Path) -> io::Result<PathBuf> {
	let dir = cache.join("share-inbox");
	private_dirs().recursive(true).create(&dir)?;
	if !open_no_follow(&dir, File::options().read(true))?
		.metadata()?
		.is_dir()
	{
		return Err(io::ErrorKind::NotADirectory.into());
	}
	Ok(dir)
}

pub(super) fn reset(cache: &Path) {
	let Ok(entries) = directory(cache).and_then(fs::read_dir) else {
		return;
	};
	for entry in entries.flatten() {
		let path = entry.path();
		let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
			continue;
		};
		let owned = stem == "Image"
			|| stem
				.strip_prefix("Image-")
				.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
		if owned
			&& let Some(ext) = path.extension().and_then(|s| s.to_str())
			&& CHAT_PICTURES
				.iter()
				.any(|p| p.kind.extension() == Some(ext))
		{
			remove(&path);
		}
	}
}

fn copy_picture(file: File, cache: &Path) -> io::Result<PathBuf> {
	let meta = file.metadata()?;
	if !meta.is_file() || meta.len() > MAX_BYTES {
		return Err(io::ErrorKind::InvalidData.into());
	}
	let mut bytes = Vec::new();
	file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
	if bytes.len() as u64 > MAX_BYTES {
		return Err(io::ErrorKind::FileTooLarge.into());
	}
	let format = Format::sniff(&bytes)
		.filter(|f| supports_picture(f.file_type()))
		.ok_or(io::ErrorKind::InvalidData)?;
	stencil_image::decode(format, &bytes, LIMITS).map_err(|_| io::ErrorKind::InvalidData)?;

	let ext = format
		.file_type()
		.extension()
		.ok_or(io::ErrorKind::InvalidData)?;
	static NEXT: AtomicU64 = AtomicU64::new(1);
	let id = NEXT.fetch_add(1, Ordering::Relaxed);
	let path = directory(cache)?.join(format!("Image-{id}.{ext}"));
	let mut output = private_files().create_new(true).write(true).open(&path)?;
	if let Err(error) = output.write_all(&bytes) {
		remove(&path);
		return Err(error);
	}
	Ok(path)
}

#[cfg(target_env = "ohos")]
fn failed(error: io::Error) {
	*INBOX.lock() = Inbox::Empty;
	tracing::warn!(%error, "cannot receive shared image");
	let _ = super::services::request("shareFailed", &[]);
}

#[cfg(target_env = "ohos")]
#[unsafe(no_mangle)]
unsafe extern "C" fn stencil_ohos_receive(fd: i32) -> bool {
	use std::os::fd::BorrowedFd;

	use stencil_thread::{Qos, blocking};

	if fd < 0 || !INBOX.lock().begin(SystemTime::now()) {
		return false;
	}
	// SAFETY: ArkTS keeps the file open through this call. Only the owned
	// duplicate crosses to the worker.
	let file = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned();
	let result = file.and_then(|file| {
		blocking::run(Qos::User, move || {
			match copy_picture(File::from(file), &stencil_os::user::temp_dir()) {
				Ok(path) => {
					*INBOX.lock() = Inbox::Waiting { path: path.clone(), created: SystemTime::now() };
					super::send_event(crate::Event::Received(vec![path]));
				},
				Err(error) => failed(error),
			}
		})
	});
	if let Err(error) = result {
		failed(error);
	}
	true
}

#[cfg(test)]
mod tests {
	use std::os::unix::fs::{PermissionsExt, symlink};

	use super::*;

	fn screenshot(dir: &Path) -> (PathBuf, Vec<u8>) {
		let mut bytes = Vec::new();
		stencil_image::encode_png(2, 2, &[stencil_color::Rgba8::new(9, 8, 7, 255); 4], &mut bytes)
			.unwrap();
		let path = dir.join("incoming.txt");
		fs::write(&path, &bytes).unwrap();
		(path, bytes)
	}

	#[test]
	fn one_private_copy_survives_source_removal_and_is_released_on_cancel() {
		let dir = tempfile::tempdir().unwrap();
		let (source, png) = screenshot(dir.path());
		assert!(INBOX.lock().begin(SystemTime::now()));
		assert!(!INBOX.lock().begin(SystemTime::now()));
		let path = copy_picture(File::open(&source).unwrap(), dir.path()).unwrap();
		fs::remove_file(&source).unwrap();
		assert_eq!(fs::read(&path).unwrap(), png);
		assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
		let created = SystemTime::now();
		*INBOX.lock() = Inbox::Waiting { path: path.clone(), created };
		assert!(!INBOX.lock().begin(SystemTime::now()));
		let files = [path.clone()];
		assert!(remaining(&files).is_some());
		let other = dir.path().join("another.png");
		fs::write(&other, &png).unwrap();
		discard(std::slice::from_ref(&other));
		assert!(other.exists() && path.exists());
		discard(&files);
		assert!(!path.exists());
		assert_eq!(remaining(&files), None);
		assert!(INBOX.lock().begin(SystemTime::now()));
		*INBOX.lock() = Inbox::Empty;
	}

	#[test]
	fn expired_copy_yields_to_a_new_share_before_the_old_timer_runs() {
		let dir = tempfile::tempdir().unwrap();
		let (source, png) = screenshot(dir.path());
		let copy = || copy_picture(File::open(&source).unwrap(), dir.path()).unwrap();
		let old = copy();
		let created = SystemTime::now();
		let mut inbox = Inbox::Waiting { path: old.clone(), created };
		let deadline = created + LIFETIME;
		assert!(!inbox.begin(deadline - Duration::from_millis(1)));
		assert!(inbox.begin(deadline));
		assert!(!old.exists());
		let new = copy();
		inbox = Inbox::Waiting { path: new.clone(), created: deadline };
		let stale = [old];
		assert_eq!(inbox.remaining(&stale, created), None);
		assert_eq!(inbox.remaining(&stale, deadline), None);
		inbox.discard(&stale);
		assert_eq!(fs::read(&new).unwrap(), png);
		let paths = [new.clone()];
		assert_eq!(inbox.remaining(&paths, deadline), Some(LIFETIME));
		assert_eq!(inbox.remaining(&paths, deadline + LIFETIME), None);
		assert!(!new.exists());
		assert!(inbox.begin(deadline + LIFETIME));
	}

	#[test]
	fn rejects_truncated_disguised_and_oversize_files_before_publication() {
		let dir = tempfile::tempdir().unwrap();
		let (source, png) = screenshot(dir.path());
		for bytes in [&png[..24], b"not an image".as_slice()] {
			fs::write(&source, bytes).unwrap();
			assert!(copy_picture(File::open(&source).unwrap(), dir.path()).is_err());
		}
		File::create(&source)
			.unwrap()
			.set_len(MAX_BYTES + 1)
			.unwrap();
		assert!(copy_picture(File::open(&source).unwrap(), dir.path()).is_err());
		assert!(!dir.path().join("share-inbox").exists());
	}

	#[test]
	fn restart_removes_only_owned_copies_and_never_follows_a_redirected_inbox() {
		let dir = tempfile::tempdir().unwrap();
		let (source, png) = screenshot(dir.path());
		let copy = copy_picture(File::open(&source).unwrap(), dir.path()).unwrap();
		reset(dir.path());
		assert!(!copy.exists());
		assert_eq!(fs::read(&source).unwrap(), png);
		let inbox = copy.parent().unwrap();
		fs::remove_dir(inbox).unwrap();
		let other = tempfile::tempdir().unwrap();
		let target = other.path().join(copy.file_name().unwrap());
		fs::write(&target, b"keep").unwrap();
		symlink(other.path(), inbox).unwrap();
		reset(dir.path());
		assert!(copy_picture(File::open(&source).unwrap(), dir.path()).is_err());
		assert_eq!(fs::read(target).unwrap(), b"keep");
	}
}
