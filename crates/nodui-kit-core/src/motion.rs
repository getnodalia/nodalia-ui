//! How a scroll moves by itself: it coasts, gives way a little past its ends, and comes back.
//!
//! Only arithmetic, in pixels and seconds. A step is the exact solution over its time, so the same gesture ends
//! in the same place at 30, 60 or 240 frames per second. The limits of the stretch and the constants are those
//! of the derived engine (`crates/egui/src/containers/scroll_physics.rs`), so that a panel feels the same in
//! both.

use core::f64::consts::E;

/// While it coasts, the speed falls to 1/e in this time.
const COAST: f64 = 0.5;
/// The same for the spring that brings it back from past an end.
const SPRING: f64 = 0.1;
/// Closer than this to where it is going, it is there.
const STILL: f64 = 0.5;

/// How far it gives way past an end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Give {
    /// How much of the first pixels of a pull shows.
    slope: f64,
    /// The most it stretches, as a part of what is in view.
    most: f64,
}

pub(crate) const FINGER: Give = Give {
    slope: 0.45,
    most: 0.15,
};

/// The system speeds up what a trackpad says, so it gives way less.
pub(crate) const TRACKPAD: Give = Give {
    slope: 0.25,
    most: 0.07,
};

impl Give {
    /// Pull by `delta` something `view` high that is `stretch` past an end. Returns how far past it is then,
    /// and how much of the pull was left when it came back to the end.
    pub fn pull(self, stretch: f64, delta: f64, view: f64) -> (f64, f64) {
        let most = view * self.most;
        if most <= 0.0 || !most.is_finite() {
            return (0.0, 0.0);
        }
        // stretch = most · (1 − 1 / (slope · pulled / most + 1)), which is what iOS does. Undone and done
        // again, many small pulls are the same as a large one.
        let side = if stretch == 0.0 { delta } else { stretch }.signum();
        let share = (stretch.abs() / most).min(0.999);
        let pulled = most / self.slope * (1.0 / (1.0 - share) - 1.0) + delta * side;
        if pulled <= 0.0 {
            return (0.0, pulled * side);
        }
        let shown = most * (1.0 - 1.0 / (self.slope * pulled / most + 1.0));
        (shown * side, 0.0)
    }

    /// `speed`, or the one that takes the spring as far as it may go from `stretch`.
    pub fn bounce(self, stretch: f64, speed: f64, view: f64) -> f64 {
        // From rest at the end, a speed of v goes as far as v · SPRING / e.
        let room = (view * self.most - stretch.abs()).max(0.0);
        speed.abs().min(room * E / SPRING).copysign(speed)
    }
}

/// Something that moves on its own along a line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Moving {
    /// From 0 to `end`.
    pub at: f64,
    /// How far past the end it is at, or before the start if negative.
    pub stretch: f64,
    /// In pixels per second.
    pub speed: f64,
}

impl Moving {
    pub fn is_still(&self) -> bool {
        self.speed == 0.0 && self.stretch == 0.0
    }

    /// Let `time` pass. `view` is how much is in view, and without `give` it stops dead at its ends.
    pub fn step(&mut self, mut time: f64, end: f64, view: f64, give: Option<Give>) {
        if !(self.speed.is_finite() && self.stretch.is_finite() && time > 0.0) {
            (self.speed, self.stretch) = (0.0, 0.0);
            return;
        }
        if self.stretch == 0.0 {
            if self.speed.abs() * COAST < STILL {
                self.speed = 0.0;
                return;
            }
            let later = self.speed * (-time / COAST).exp();
            let to = self.at + (self.speed - later) * COAST;
            let edge = to.clamp(0.0, end);
            if to == edge {
                (self.at, self.speed) = (to, later);
                return;
            }
            // It gets to the end on the way, and goes on from there with the speed and the time it has left.
            let there = self.speed - (edge - self.at) / COAST;
            time -= COAST * (self.speed / there).ln();
            self.at = edge;
            self.speed = give.map_or(0.0, |g| g.bounce(0.0, there, view));
            if self.speed == 0.0 || time.is_nan() {
                self.speed = 0.0;
                return;
            }
            time = time.max(0.0);
        }
        // A spring that comes back as fast as it can without going past.
        let fade = (-time / SPRING).exp();
        let push = self.speed + self.stretch / SPRING;
        self.stretch = (self.stretch + push * time) * fade;
        self.speed = (self.speed - push * time / SPRING) * fade;
        if self.stretch.abs() < STILL && self.speed.abs() * SPRING < STILL {
            (self.stretch, self.speed) = (0.0, 0.0);
        }
    }
}

/// Something between off and on that takes a while to go from one to the other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Fade(f32);

impl Fade {
    pub fn is_at(self, on: bool) -> bool {
        self.0 == f32::from(u8::from(on))
    }

    pub fn finish(&mut self, on: bool) {
        self.0 = f32::from(u8::from(on));
    }

    /// Let `time` pass of the `whole` that all the way takes.
    pub fn step(&mut self, on: bool, time: f32, whole: f32) {
        let way = time / whole;
        if !(0.0..1.0).contains(&way) {
            self.finish(on);
        } else if on {
            self.0 = (self.0 + way).min(1.0);
        } else {
            self.0 = (self.0 - way).max(0.0);
        }
    }

    /// From 0 to 1, fast at first.
    pub fn shown(self) -> f32 {
        1.0 - (1.0 - self.0).powi(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut m: Moving, rate: f64, time: f64) -> Moving {
        for _ in 0..(rate * time) as usize {
            m.step(1.0 / rate, 1_000.0, 400.0, Some(FINGER));
        }
        m
    }

    #[test]
    fn a_fling_ends_in_the_same_place_at_any_rate() {
        let fling = Moving {
            speed: 1_200.0,
            ..Moving::default()
        };
        for rate in [24.0, 60.0, 240.0] {
            let end = run(fling, rate, 6.0);
            assert!(end.is_still());
            assert!((end.at - 600.0).abs() < 1.0, "{rate}: {end:?}");
        }
        // Half a second in, on its way past the end: it gives way the same.
        let fling = Moving {
            at: 700.0,
            speed: 3_000.0,
            ..Moving::default()
        };
        let one = run(fling, 20.0, 0.2);
        let other = run(fling, 200.0, 0.2);
        assert!(one.stretch > 5.0 && one.at == 1_000.0, "{one:?}");
        assert!(
            (one.stretch - other.stretch).abs() < 0.01,
            "{one:?} {other:?}"
        );
    }

    #[test]
    fn it_never_stretches_more_than_it_may_and_comes_back() {
        for speed in [100.0, -5_000.0, 1e9] {
            let mut m = Moving {
                at: 500.0,
                speed,
                ..Moving::default()
            };
            let mut most = 0.0_f64;
            for _ in 0..600 {
                m.step(1.0 / 60.0, 1_000.0, 400.0, Some(FINGER));
                most = most.max(m.stretch.abs());
                assert!((0.0..=1_000.0).contains(&m.at));
            }
            assert!(most <= 60.0 && m.is_still(), "{speed}: {most} {m:?}");
        }
        let mut hard = Moving {
            at: 990.0,
            speed: 5_000.0,
            ..Moving::default()
        };
        hard.step(0.1, 1_000.0, 400.0, None);
        assert_eq!((hard.at, hard.is_still()), (1_000.0, true));
    }

    #[test]
    fn many_small_pulls_are_one_large_and_letting_go_the_other_way_is_undone() {
        let (whole, _) = FINGER.pull(0.0, 90.0, 400.0);
        let small = (0..90).fold(0.0, |s, _| FINGER.pull(s, 1.0, 400.0).0);
        assert!((whole - small).abs() < 1e-6);
        assert!(whole > 20.0 && whole < 60.0);
        let (back, rest) = FINGER.pull(whole, -100.0, 400.0);
        assert_eq!(back, 0.0);
        assert!((rest + 10.0).abs() < 1e-6, "ten were left for the content");
        assert!(TRACKPAD.pull(0.0, -1e12, 400.0).0 >= -28.0);
    }

    #[test]
    fn hostile_numbers_stop_it() {
        for speed in [f64::NAN, f64::INFINITY] {
            let mut m = Moving {
                speed,
                ..Moving::default()
            };
            m.step(0.1, 10.0, 10.0, Some(FINGER));
            assert!(m.is_still());
        }
        let mut m = Moving {
            speed: 100.0,
            ..Moving::default()
        };
        m.step(1e300, 0.0, 0.0, Some(FINGER));
        assert!(m.is_still() && m.at == 0.0);
        assert_eq!(FINGER.pull(0.0, 5.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn a_fade_takes_its_time_and_none_if_it_has_none() {
        let mut fade = Fade::default();
        fade.step(true, 0.05, 0.1);
        assert!(!fade.is_at(true) && fade.shown() > 0.5);
        fade.step(true, 0.06, 0.1);
        assert!(fade.is_at(true));
        fade.step(false, 0.0, 0.0);
        assert!(fade.is_at(false));
    }
}
