use std::{
	sync::atomic::{AtomicUsize, Ordering},
	thread::{self, JoinHandle},
};

use parking_lot::Mutex;
use stencil_thread::{Builder, Qos};

use super::{CameraError, Frame};

// One id per open handle, a fresh callback token per foreground capture.
struct Listener {
	id:    usize,
	token: Option<usize>,
	wake:  flume::Sender<()>,
}

struct Registry {
	active:    bool,
	listeners: Vec<Listener>,
}

static STREAMS: Mutex<Registry> = Mutex::new(Registry { active: true, listeners: Vec::new() });

fn next_id() -> usize {
	static NEXT: AtomicUsize = AtomicUsize::new(1);
	NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Revoke old receiver tokens immediately. The camera thread owns teardown
/// and creates a fresh capture when the ability returns to the foreground.
pub fn lifecycle(active: bool) {
	let mut streams = STREAMS.lock();
	streams.active = active;
	for listener in &mut streams.listeners {
		if listener.token.is_some() != active {
			listener.token = active.then(next_id);
			let _ = listener.wake.try_send(());
		}
	}
}

pub(super) fn arrived(token: usize) {
	if let Some(listener) = STREAMS
		.lock()
		.listeners
		.iter()
		.find(|l| l.token == Some(token))
	{
		let _ = listener.wake.try_send(());
	}
}

fn desired(id: usize) -> Option<usize> {
	STREAMS.lock().listeners.iter().find(|l| l.id == id)?.token
}

pub struct Camera {
	id:     usize,
	worker: Option<JoinHandle<()>>,
}

impl Drop for Camera {
	fn drop(&mut self) {
		STREAMS.lock().listeners.retain(|l| l.id != self.id);
		if let Some(worker) = self.worker.take()
			&& worker.thread().id() != thread::current().id()
		{
			let _ = worker.join();
		}
	}
}

pub(super) fn open<F: FnMut() -> Option<Frame>>(
	start: impl Fn(usize) -> Result<F, CameraError> + Send + 'static,
	mut sink: impl FnMut(Frame) + Send + 'static,
) -> Result<Camera, CameraError> {
	let (started, ready) = flume::bounded(1);
	let (wake, events) = flume::bounded(1);
	let id = next_id();
	let mut camera = Camera { id, worker: None };
	{
		let mut streams = STREAMS.lock();
		let token = streams.active.then(next_id);
		let _ = wake.try_send(());
		streams.listeners.push(Listener { id, token, wake });
	}
	let run = move || {
		let mut started = Some(started);
		let mut capture: Option<(usize, F)> = None;
		while events.recv().is_ok() {
			if let Some((token, read)) = &mut capture
				&& desired(id) == Some(*token)
			{
				if let Some(frame) = read()
					&& desired(id) == Some(*token)
				{
					sink(frame);
				}
				continue;
			}

			drop(capture.take());
			let token = desired(id);
			let next = token.map(|t| start(t).map(|read| (t, read))).transpose();
			if desired(id) != token {
				continue;
			}
			let result = next.map(|next| capture = next);
			if let Some(started) = started.take() {
				let failed = result.is_err();
				if started.send(result).is_err() || failed {
					return;
				}
			} else if let Err(error) = result {
				tracing::warn!(%error, "cannot resume camera");
				if let Some(listener) = STREAMS
					.lock()
					.listeners
					.iter_mut()
					.find(|l| l.token == token)
				{
					listener.token = None;
				}
			}
		}
	};
	camera.worker = Some(
		Builder::new("camera", Qos::User)
			.spawn(run)
			.map_err(|e| CameraError::Failed(e.to_string()))?,
	);
	ready
		.recv()
		.map_err(|e| CameraError::Failed(e.to_string()))??;
	Ok(camera)
}

#[cfg(test)]
mod tests {
	use std::time::Duration;

	use super::*;

	const WAIT: Duration = Duration::from_secs(5);

	#[test]
	fn only_live_cameras_resume_with_fresh_callbacks() {
		let (opened, sessions) = flume::unbounded();
		let (advance, proceed) = flume::bounded(0);
		let (sent, delivered) = flume::unbounded();
		lifecycle(false);
		let camera = open(
			move |token| {
				let (reading, reads) = flume::unbounded();
				opened.send((token, reads)).unwrap();
				let proceed = proceed.clone();
				Ok(move || {
					reading.send(()).unwrap();
					proceed.recv_timeout(WAIT).unwrap();
					Some(Frame { width: 1, height: 1, luma: vec![42], rgba: vec![] })
				})
			},
			move |frame| sent.send(frame.luma).unwrap(),
		)
		.unwrap();

		assert!(sessions.is_empty());
		lifecycle(true);
		let (first, reads) = sessions.recv_timeout(WAIT).unwrap();
		arrived(first);
		reads.recv_timeout(WAIT).unwrap();
		lifecycle(false);
		lifecycle(true);
		advance.send_timeout((), WAIT).unwrap();
		let (second, resumed) = sessions.recv_timeout(WAIT).unwrap();
		assert_ne!(first, second);
		assert!(reads.is_disconnected());
		assert!(delivered.is_empty());

		lifecycle(true);
		arrived(first);
		assert_eq!(
			resumed.recv_timeout(Duration::from_millis(20)),
			Err(flume::RecvTimeoutError::Timeout)
		);
		arrived(second);
		resumed.recv_timeout(WAIT).unwrap();
		advance.send_timeout((), WAIT).unwrap();
		assert_eq!(delivered.recv_timeout(WAIT).unwrap(), [42]);

		lifecycle(false);
		lifecycle(false);
		assert_eq!(resumed.recv_timeout(WAIT), Err(flume::RecvTimeoutError::Disconnected));
		drop(camera);
		lifecycle(true);
		assert!(sessions.is_disconnected());
		assert!(sessions.is_empty());

		let denied = open(|_| Err::<fn() -> Option<Frame>, _>(CameraError::Denied), |_| {});
		assert!(matches!(denied, Err(CameraError::Denied)));
	}
}
