//! Interruptible springs and motion tokens for Buddy.
//!
//! The Windows compositor runs the springs on its own thread; this crate keeps the
//! model, so a movement can be interrupted and reversed without a jump.
//! No OS code lives here.

use std::time::{Duration, Instant};

/// How close to the target counts as arrived, as a share of the distance travelled.
const SETTLE_EPS: f32 = 0.0005;

/// A mass-1 spring. `omega` is the undamped angular frequency in rad/s and `zeta` the
/// damping ratio: below 1 swings past the target, 1 is critically damped, above 1 creeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// The period the compositor's `SpringAnimation` expects. Despite the name it is
    /// `1 / omega`, not the time of one oscillation.
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Position and velocity `t` seconds after starting at `x0` with velocity `v0`,
    /// on the way to `target`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z) = (self.omega, self.zeta);
        let d = x0 - target;
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            // Critically damped.
            let c = v0 + w * d;
            let decay = (-w * t).exp();
            let x = (d + c * t) * decay;
            return (target + x, (c - w * (d + c * t)) * decay);
        }
        if z < 1.0 {
            // Underdamped: swings around the target.
            let wd = w * (1.0 - z * z).sqrt();
            let decay = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (sin, cos) = (wd * t).sin_cos();
            let x = decay * (d * cos + b * sin);
            let v = -z * w * x + decay * wd * (b * cos - d * sin);
            return (target + x, v);
        }
        // Overdamped: approaches without a swing.
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Seconds until what is left of the movement is within `eps` of the distance
    /// travelled, for `0 < eps < 1`.
    pub fn settle(&self, eps: f32) -> f32 {
        let decay = if self.zeta <= 1.0 {
            self.zeta * self.omega
        } else {
            self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt())
        };
        -eps.ln() / decay
    }

    /// How far past the target an underdamped spring swings, as a share of the way.
    pub fn overshoot(&self) -> f32 {
        if self.zeta >= 1.0 {
            0.0
        } else {
            (-self.zeta * std::f32::consts::PI / (1.0 - self.zeta * self.zeta).sqrt()).exp()
        }
    }
}

/// A value on a spring. It mirrors one running in the compositor: when the target
/// changes, the next spring starts from the position and velocity of the old one.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    spring: Spring,
    from: f32,
    velocity: f32,
    target: f32,
    start: Instant,
    instant: bool,
}

impl Animated {
    /// A value at rest.
    pub fn new(value: f32) -> Self {
        Self {
            spring: Spring::new(15.0, 1.0),
            from: value,
            velocity: 0.0,
            target: value,
            start: Instant::now(),
            instant: true,
        }
    }

    /// Where the value is heading.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Position and velocity at `now`.
    pub fn at(&self, now: Instant) -> (f32, f32) {
        if self.instant {
            return (self.target, 0.0);
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        if t > self.spring.settle(SETTLE_EPS) {
            return (self.target, 0.0);
        }
        self.spring.sample(self.from, self.velocity, self.target, t)
    }

    /// Position at `now`.
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }

    /// Whether the value has come to rest.
    pub fn settled(&self, now: Instant) -> bool {
        self.instant
            || now.saturating_duration_since(self.start).as_secs_f32()
                > self.spring.settle(SETTLE_EPS)
    }

    /// Time from `now` until the value stays within `eps` of its target, for `eps > 0`.
    pub fn left(&self, now: Instant, eps: f32) -> Duration {
        if self.settled(now) {
            return Duration::ZERO;
        }
        const STEP: f32 = 0.002;
        let gone = now.saturating_duration_since(self.start).as_secs_f32();
        let end = self.spring.settle(SETTLE_EPS);
        // One step past the end, where `at` reports the target exactly, so the scan
        // always finds a time that is within any positive `eps`.
        let last = ((end.max(gone) - gone) / STEP).ceil() as u32 + 1;
        let error = |i: u32| {
            let t = gone + i as f32 * STEP;
            if t > end {
                return 0.0;
            }
            let x = self
                .spring
                .sample(self.from, self.velocity, self.target, t)
                .0;
            (x - self.target).abs()
        };
        (0..=last)
            .rev()
            .find(|&i| error(i) > eps)
            .map_or(Duration::ZERO, |i| {
                Duration::from_secs_f32((i + 1) as f32 * STEP)
            })
    }

    /// Put the value somewhere at once, cancelling any movement.
    pub fn set(&mut self, value: f32) {
        self.from = value;
        self.velocity = 0.0;
        self.target = value;
        self.instant = true;
    }

    /// Head for `target` with `spring`, keeping position and velocity; `None` jumps
    /// there at once. Returns the velocity the movement starts with.
    ///
    /// Heading for the target the value already has leaves a running movement alone,
    /// so asking twice does not restart the spring.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        let (x, v) = self.at(now);
        if !self.instant && self.target == target {
            return v;
        }
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        if (x - target).abs() < 1e-6 && v.abs() < 1e-6 {
            self.set(target);
            return 0.0;
        }
        self.from = x;
        self.velocity = v;
        self.target = target;
        self.spring = spring;
        self.start = now;
        self.instant = false;
        v
    }
}

/// Motion tokens for the island: which springs it moves on and how long its fades last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Motion {
    /// The user or Windows asked for less movement: values jump and fades are short.
    pub reduced: bool,
}

impl Motion {
    /// Opening the island (compact to extended): soft, with a hint of bounce.
    pub fn open(&self) -> Option<Spring> {
        self.spring(21.0, 0.78)
    }

    /// Closing the island: quick and calm, without a bounce.
    pub fn close(&self) -> Option<Spring> {
        self.spring(24.0, 0.92)
    }

    /// Small hover and press feedback drawn by the shell.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(32.0, 1.0)
    }

    /// Content fading into the glass.
    pub fn content_in(&self) -> Duration {
        self.time(160)
    }

    /// Content fading out before the shape changes.
    pub fn content_out(&self) -> Duration {
        self.time(90)
    }

    fn spring(&self, omega: f32, zeta: f32) -> Option<Spring> {
        (!self.reduced).then(|| Spring::new(omega, zeta))
    }

    fn time(&self, ms: u64) -> Duration {
        if self.reduced {
            Duration::ZERO
        } else {
            Duration::from_millis(ms)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_and_overshoots_as_configured() {
        let s = Spring::new(15.0, 0.7);
        let peak = (0..3000)
            .map(|i| s.sample(0.0, 0.0, 1.0, i as f32 / 1000.0).0)
            .fold(0.0, f32::max);
        assert!((peak - 1.0 - s.overshoot()).abs() < 2e-3);
        assert!((s.sample(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
        assert_eq!(Spring::new(15.0, 1.0).overshoot(), 0.0);
        assert_eq!(Spring::new(15.0, 1.6).overshoot(), 0.0);
    }

    #[test]
    fn starts_where_it_is_told_with_the_velocity_it_is_given() {
        let s = Spring::new(12.0, 0.8);
        assert_eq!(s.sample(3.0, -4.0, 8.0, 0.0), (3.0, -4.0));
        assert_eq!(s.sample(3.0, -4.0, 8.0, -1.0), (3.0, -4.0));
    }

    #[test]
    fn velocity_is_the_derivative_of_position() {
        for z in [0.5, 0.8, 1.0, 1.6] {
            let s = Spring::new(12.0, z);
            let h = 1e-3;
            for t in [0.05f32, 0.2, 0.5] {
                let ahead = s.sample(3.0, -4.0, 8.0, t + h).0;
                let behind = s.sample(3.0, -4.0, 8.0, t - h).0;
                let slope = (ahead - behind) / (2.0 * h);
                let v = s.sample(3.0, -4.0, 8.0, t).1;
                assert!((slope - v).abs() < 0.05, "zeta {z}, t {t}: {slope} vs {v}");
            }
        }
    }

    #[test]
    fn every_damping_ratio_settles_on_the_target() {
        for z in [0.4, 0.78, 1.0, 1.6] {
            let s = Spring::new(18.0, z);
            let end = s.settle(0.0005);
            assert!(end > 0.0 && end < 2.0, "zeta {z}: {end}");
            let (x, v) = s.sample(0.0, 0.0, 100.0, end);
            // `settle` bounds the decaying envelope; an underdamped swing can sit past it by
            // 1/sqrt(1 - zeta^2) and a critically damped one by its (1 + omega t) factor.
            assert!((x - 100.0).abs() < 0.5, "zeta {z}: {x}");
            assert!(v.abs() < 10.0, "zeta {z}: velocity {v}");
            // Half a second later every ratio has all but arrived.
            let (x, v) = s.sample(0.0, 0.0, 100.0, end + 0.5);
            assert!((x - 100.0).abs() < 0.01, "zeta {z}: {x} later");
            assert!(v.abs() < 0.1, "zeta {z}: velocity {v} later");
        }
    }

    #[test]
    fn the_compositor_period_is_one_over_omega() {
        // 1 / 16 is exact in binary, so the period is exactly 62.5 ms.
        let s = Spring::new(16.0, 0.8);
        assert_eq!(
            s.period(),
            Duration::from_millis(62) + Duration::from_micros(500)
        );
        let s = Spring::new(20.0, 0.8);
        assert!((s.period().as_secs_f32() - 0.05).abs() < 1e-6);
    }

    #[test]
    fn interrupting_does_not_jump() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(90);
        let (x, v) = a.at(mid);
        assert!(v > 0.0, "still on its way");
        let started = a.go(mid, 20.0, Some(Spring::new(19.0, 1.0)));
        let (x2, v2) = a.at(mid);
        assert!((x - x2).abs() < 1e-4, "{x} vs {x2}");
        assert!((v - v2).abs() < 1e-4, "{v} vs {v2}");
        assert!((started - v).abs() < 1e-4);
        assert_eq!(a.target(), 20.0);
    }

    #[test]
    fn the_same_target_does_not_restart_the_spring() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(80);
        let before = a.at(mid);
        a.go(mid, 100.0, Some(Spring::new(30.0, 1.0)));
        let after = a.at(mid);
        assert!((before.0 - after.0).abs() < 1e-6);
        assert!((before.1 - after.1).abs() < 1e-6);
    }

    #[test]
    fn a_value_at_its_target_stays_at_rest() {
        let t0 = Instant::now();
        let mut a = Animated::new(5.0);
        a.go(t0, 5.0, Some(Spring::new(20.0, 0.7)));
        assert!(a.settled(t0));
        assert_eq!(a.value(t0 + Duration::from_millis(50)), 5.0);
        a.set(9.0);
        assert!(a.settled(t0));
        assert_eq!(a.value(t0), 9.0);
    }

    #[test]
    fn left_is_when_the_value_settles() {
        let t0 = Instant::now();
        for z in [0.5, 0.78, 1.0, 1.6] {
            let s = Spring::new(21.0, z);
            let mut a = Animated::new(0.0);
            assert_eq!(a.left(t0, 1.0), Duration::ZERO);
            a.go(t0, 300.0, Some(s));
            let there = a.left(t0, 1.0);
            assert!(there > Duration::ZERO && there < Duration::from_millis(1500));
            let before = t0 + there - Duration::from_millis(5);
            let early = (a.value(before) - 300.0).abs();
            assert!(
                early > 1.0,
                "zeta {z}: within 1.0 already 5 ms before {there:?} ({early})"
            );
            for ms in (0..=1500).step_by(25) {
                let at = t0 + there + Duration::from_millis(ms);
                let v = a.value(at);
                assert!(
                    (v - 300.0).abs() <= 1.0,
                    "zeta {z}: {v} at {ms} ms after {there:?}"
                );
            }
            assert!(a.settled(t0 + Duration::from_secs(2)), "zeta {z}");
        }
    }

    #[test]
    fn motion_tokens_are_gentle_enough_for_a_small_island() {
        let m = Motion::default();
        let open = m.open().unwrap();
        let close = m.close().unwrap();
        assert!(
            open.overshoot() > 0.0 && open.overshoot() < 0.12,
            "{}",
            open.overshoot()
        );
        assert!(close.overshoot() < 0.02, "{}", close.overshoot());
        assert!(m.open().unwrap().settle(0.001) < 1.2);
        assert!(m.content_in() > m.content_out());
        assert!(m.feedback().unwrap().overshoot() < 0.01);
    }

    #[test]
    fn reduced_motion_is_instant() {
        let m = Motion { reduced: true };
        assert!(m.open().is_none() && m.close().is_none() && m.feedback().is_none());
        assert_eq!(m.content_in(), Duration::ZERO);
        assert_eq!(m.content_out(), Duration::ZERO);
        let now = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(now, 5.0, m.open());
        assert_eq!(a.value(now), 5.0);
        assert!(a.settled(now));
    }
}
