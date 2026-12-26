#[derive(Default)]
pub(super) struct Keyboard {
	pub height: u32,
	measured:   u32,
	motion:     Option<Motion>,
}

struct Motion {
	start:    f64,
	from:     u32,
	to:       u32,
	duration: f64,
	curve:    Curve,
}

pub(super) enum Curve {
	Linear,
	Bezier([f64; 4]),
	Spring([f64; 4]),
}

impl Curve {
	pub fn new(kind: i32, p: [f64; 4]) -> Self {
		match kind {
			0 => Self::Linear,
			1 if p.iter().all(|v| v.is_finite()) && p[1..].iter().all(|v| *v > 0.) => Self::Spring(p),
			2 if p.iter().all(|v| v.is_finite())
				&& (0.0..=1.0).contains(&p[0])
				&& (0.0..=1.0).contains(&p[2]) =>
			{
				Self::Bezier(p)
			},
			_ => Self::Bezier([0.2, 0., 0.2, 1.]),
		}
	}

	fn sample(&self, seconds: f64, duration: f64) -> f64 {
		let t = seconds / duration;
		match *self {
			Self::Linear => t,
			Self::Bezier([x1, y1, x2, y2]) => {
				let cubic = |u: f64, a: f64, b: f64| {
					let v = 1. - u;
					u * (3. * v * (v * a + u * b) + u * u)
				};
				let (mut lo, mut hi) = (0., 1.);
				for _ in 0..16 {
					let mid = (lo + hi) * 0.5;
					if cubic(mid, x1, x2) < t {
						lo = mid;
					} else {
						hi = mid;
					}
				}
				cubic((lo + hi) * 0.5, y1, y2)
			},
			Self::Spring([velocity, mass, stiffness, damping]) => {
				let decay = damping / (2. * mass);
				let d = decay * decay - stiffness / mass;
				let v = decay - velocity;
				let w = d.abs().sqrt();
				let residual = if w < 1e-6 {
					(1. + v * seconds) * (-decay * seconds).exp()
				} else if d < 0. {
					let (sin, cos) = (w * seconds).sin_cos();
					(cos + v / w * sin) * (-decay * seconds).exp()
				} else {
					let a = (1. + v / w) * 0.5;
					a * ((w - decay) * seconds).exp() + (1. - a) * ((-w - decay) * seconds).exp()
				};
				1. - residual
			},
		}
	}
}

impl Keyboard {
	pub fn moving(&self) -> bool {
		self.motion.is_some()
	}

	pub fn observe(&mut self, height: u32) {
		self.measured = height;
		if !self.moving() {
			self.height = height;
		}
	}

	pub fn begin(&mut self, now: f64, begin: u32, end: u32, ms: u32, curve: Curve) {
		let from = if self.moving() || self.height > 0 {
			self.height
		} else {
			begin
		};
		let duration = if matches!(curve, Curve::Spring(_)) {
			3.
		} else {
			f64::from(ms.min(3000)) / 1000.
		};
		if duration == 0. || from == end {
			self.finish(end);
			return;
		}
		self.height = from;
		self.motion = Some(Motion { start: now, from, to: end, duration, curve });
	}

	pub fn settle(&mut self, showing: bool, height: u32) {
		if self.motion.as_ref().is_some_and(|m| (m.to > 0) != showing) {
			return;
		}
		self.finish(height);
	}

	fn finish(&mut self, height: u32) {
		self.motion = None;
		self.observe(height);
	}

	pub fn interrupt(&mut self) {
		self.finish(self.measured);
	}

	pub fn advance(&mut self, now: f64) {
		let Some(m) = &self.motion else {
			return;
		};
		let elapsed = (now - m.start).max(0.);
		let progress = m.curve.sample(elapsed, m.duration);
		if elapsed >= m.duration || !progress.is_finite() || progress >= 0.9999 {
			let end = if self.measured > 0 && m.to > 0 && self.measured != m.from {
				self.measured
			} else {
				m.to
			};
			self.finish(end);
		} else {
			self.height = (f64::from(m.from)
				+ (f64::from(m.to) - f64::from(m.from)) * progress.max(0.))
			.round() as u32;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn early_insets_dont_jump_and_actual_height_wins_on_landing() {
		let mut k = Keyboard::default();
		k.begin(1., 0, 800, 250, Curve::Linear);
		k.observe(840);
		k.advance(1.125);
		assert_eq!(k.height, 400);
		assert!(k.moving());
		k.advance(1.25);
		assert_eq!(k.height, 840);
		assert!(!k.moving());
		k.begin(2., 840, 0, 250, Curve::Linear);
		k.observe(0);
		k.advance(2.125);
		assert_eq!(k.height, 420);
		k.settle(false, 0);
		assert_eq!(k.height, 0);
		assert!(!k.moving());
	}

	#[test]
	fn reversal_ignores_stale_completion_and_preserves_position() {
		let mut k = Keyboard::default();
		k.begin(0., 0, 800, 500, Curve::Linear);
		k.advance(0.125);
		k.begin(0.125, 800, 0, 250, Curve::Linear);
		k.settle(true, 800);
		assert_eq!(k.height, 200);
		k.advance(0.25);
		assert_eq!(k.height, 100);
		k.advance(0.375);
		assert_eq!(k.height, 0);
	}

	#[test]
	fn disabled_animation_and_interrupted_spring_apply_real_insets() {
		let mut k = Keyboard::default();
		k.begin(0., 0, 800, 0, Curve::new(0, [0.; 4]));
		assert_eq!(k.height, 800);
		assert!(!k.moving());
		k.begin(0., 800, 0, 0, Curve::new(1, [0., 1., 100., 20.]));
		k.advance(0.1);
		assert_eq!(k.height, 589);
		k.observe(0);
		k.interrupt();
		assert_eq!(k.height, 0);
		assert!(!k.moving());
		k.begin(1., 0, 800, 500, Curve::new(2, [0., 0., 1., 1.]));
		k.advance(1.25);
		assert_eq!(k.height, 400);
		k.settle(true, 760);
		assert_eq!(k.height, 760);
	}
}
