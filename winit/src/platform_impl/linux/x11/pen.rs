//! A drawing tablet's pen from XInput2 valuators (plain Rust: `tests/pen_patches.rs` includes this
//! file and runs its tests on every platform).
//!
//! The X server lists each end of a pen as a pointer device of its own, with a valuator for each
//! thing it reports. xf86-input-wacom, xf86-input-libinput and Xwayland give those valuators the
//! same labels. An event carries only the valuators that changed, so the last values are kept.

use crate::event::{Pen, PenTool};

/// What the ends of a tilt valuator that does not give degrees stand for.
const TILT_DEGREES: f64 = 60.0;

/// What a valuator of a pen carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PenAxis {
    /// "Abs Pressure".
    Pressure,
    /// "Abs Tilt X".
    TiltX,
    /// "Abs Tilt Y".
    TiltY,
    /// "Abs Rotary Z", the barrel of an Art Pen.
    Rotation,
}

/// A valuator as the X server lists it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Valuator {
    pub axis: PenAxis,
    pub number: i32,
    pub min: f64,
    pub max: f64,
    pub value: f64,
}

impl Valuator {
    /// Where the value is in the valuator's range, 0..1.
    fn unit(&self) -> f64 {
        let span = self.max - self.min;
        let unit = (self.value - self.min) / span;
        if span > 0.0 && unit.is_finite() {
            unit.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn tilt(&self) -> f64 {
        // Every driver known gives degrees; a wider range can't be degrees.
        if self.min >= -90.0 && self.max <= 90.0 && self.value.is_finite() {
            self.value.clamp(-90.0, 90.0)
        } else {
            (self.unit() * 2.0 - 1.0) * TILT_DEGREES
        }
    }
}

/// One end of a pen: a device with a pressure valuator that is not for fingers.
#[derive(Debug, Clone)]
pub(crate) struct PenDevice {
    tool: PenTool,
    valuators: Vec<Valuator>,
}

impl PenDevice {
    /// The device called `name`, if it is a pen. `touch` is whether it reports touches: some
    /// touch pads and touch screens have a pressure valuator too.
    pub(crate) fn new(name: &str, touch: bool, valuators: Vec<Valuator>) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let finger = touch
            || ["touchpad", "trackpad", "touchscreen", "finger"].iter().any(|n| name.contains(n));
        if finger || !valuators.iter().any(|v| v.axis == PenAxis::Pressure) {
            return None;
        }
        let tool = if name.contains("eraser") { PenTool::Eraser } else { PenTool::Tip };
        Some(Self { tool, valuators })
    }

    /// Keep the valuators an event carries, and give the pen's state after it.
    pub(crate) fn update(&mut self, changed: &[(i32, f64)]) -> Pen {
        for &(number, value) in changed {
            for valuator in self.valuators.iter_mut().filter(|v| v.number == number) {
                valuator.value = value;
            }
        }
        let axis = |axis| self.valuators.iter().find(|v| v.axis == axis);
        let pressure = axis(PenAxis::Pressure).map(Valuator::unit);
        Pen {
            tool: self.tool,
            in_contact: pressure.is_some_and(|p| p > 0.0),
            pressure,
            tilt: axis(PenAxis::TiltX).zip(axis(PenAxis::TiltY)).map(|(x, y)| (x.tilt(), y.tilt())),
            // The middle of the range is the pen's neutral position.
            rotation: axis(PenAxis::Rotation).map(|r| ((r.unit() - 0.5) * 360.0).rem_euclid(360.0)),
            barrel: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valuator(axis: PenAxis, number: i32, min: f64, max: f64) -> Valuator {
        Valuator { axis, number, min, max, value: if min < 0.0 { 0.0 } else { min } }
    }

    fn wacom(name: &str) -> PenDevice {
        PenDevice::new(
            name,
            false,
            vec![
                valuator(PenAxis::Pressure, 2, 0.0, 65536.0),
                valuator(PenAxis::TiltX, 3, -64.0, 63.0),
                valuator(PenAxis::TiltY, 4, -64.0, 63.0),
                valuator(PenAxis::Rotation, 5, -900.0, 899.0),
            ],
        )
        .expect("a pen")
    }

    #[test]
    fn a_valuator_an_event_leaves_out_keeps_its_value() {
        let mut pen = wacom("Wacom Intuos Pro M Pen stylus");
        let down = pen.update(&[(0, 10.0), (2, 32768.0), (3, 20.0)]);
        assert_eq!((down.tool, down.in_contact), (PenTool::Tip, true));
        assert_eq!((down.pressure, down.tilt), (Some(0.5), Some((20.0, 0.0))));
        let moved = pen.update(&[(0, 11.0)]);
        assert_eq!(moved, down);
        let up = pen.update(&[(2, 0.0)]);
        assert_eq!((up.pressure, up.in_contact), (Some(0.0), false));
    }

    #[test]
    fn the_eraser_end_is_a_device_called_eraser() {
        assert_eq!(wacom("Wacom Intuos Pro M Pen eraser").update(&[]).tool, PenTool::Eraser);
        assert_eq!(wacom("xwayland-tablet eraser:12").update(&[]).tool, PenTool::Eraser);
    }

    #[test]
    fn mice_and_finger_devices_are_not_pens() {
        let pressure = vec![valuator(PenAxis::Pressure, 2, 0.0, 255.0)];
        assert!(PenDevice::new("Logitech MX", false, Vec::new()).is_none());
        assert!(PenDevice::new("ELAN Touchpad", false, pressure.clone()).is_none());
        assert!(PenDevice::new("Wacom Pen and multitouch", true, pressure.clone()).is_none());
        assert!(PenDevice::new("HUION Pen", false, pressure).is_some());
    }

    #[test]
    fn what_the_pen_lacks_is_not_reported() {
        let mut pen =
            PenDevice::new("pen", false, vec![valuator(PenAxis::Pressure, 2, 0.0, 1.0)]).unwrap();
        let sample = pen.update(&[(2, 1.0)]);
        assert_eq!((sample.pressure, sample.tilt, sample.rotation), (Some(1.0), None, None));
    }

    #[test]
    fn a_range_that_is_not_degrees_is_scaled() {
        let mut pen = PenDevice::new(
            "pen",
            false,
            vec![
                valuator(PenAxis::Pressure, 2, 0.0, 1.0),
                valuator(PenAxis::TiltX, 3, -1000.0, 1000.0),
                valuator(PenAxis::TiltY, 4, -1000.0, 1000.0),
            ],
        )
        .unwrap();
        assert_eq!(pen.update(&[(3, 1000.0), (4, -500.0)]).tilt, Some((60.0, -30.0)));
    }

    #[test]
    fn broken_values_and_ranges_read_as_zero() {
        let mut pen = PenDevice::new(
            "pen",
            false,
            vec![
                valuator(PenAxis::Pressure, 2, 5.0, 5.0),
                valuator(PenAxis::TiltX, 3, -64.0, 63.0),
                valuator(PenAxis::TiltY, 4, -64.0, 63.0),
            ],
        )
        .unwrap();
        let sample = pen.update(&[(2, f64::NAN), (3, f64::NAN)]);
        assert_eq!(sample.pressure, Some(0.0));
        assert!(sample.tilt.is_some_and(|(x, y)| x.is_finite() && y.is_finite()));
    }
}
