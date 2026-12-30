//! A WinTab packet as a pen sample (plain Rust: `tests/pen_patches.rs` includes this file and runs
//! its tests on every platform).
//!
//! WinTab 1.4 is the tablet API of drivers used with Windows Ink turned off. The driver moves the
//! mouse cursor and clicks itself, so a packet only adds what the mouse lacks. The mapping is the
//! one of Lienzo's `crates/tablet`.

use crate::event::{Pen, PenTool};

/// The fields of one packet, already scaled by the device's axes.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RawWintab {
    /// `0.0..=1.0`.
    pub pressure: f64,
    /// Azimuth, altitude and twist in degrees, or `None` for a pressure-only device. Azimuth 0
    /// points to the top of the tablet and grows clockwise; altitude is the angle from the tablet's
    /// plane, negative on some drivers while the pen is turned over.
    pub orientation: Option<(f64, f64, f64)>,
    /// `TPS_INVERT`: the eraser end is down.
    pub inverted: bool,
}

impl RawWintab {
    pub(crate) fn sample(&self) -> Pen {
        let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
        let pressure = finite(self.pressure).clamp(0.0, 1.0);
        let tilt = self.orientation.map(|(azimuth, altitude, _)| {
            let azimuth = finite(azimuth).to_radians();
            let elevation = finite(altitude).abs().min(90.0).to_radians();
            let height = elevation.sin();
            (
                (elevation.cos() * azimuth.sin()).atan2(height).to_degrees(),
                (-(elevation.cos() * azimuth.cos())).atan2(height).to_degrees(),
            )
        });
        Pen {
            tool: if self.inverted { PenTool::Eraser } else { PenTool::Tip },
            in_contact: pressure > 0.0,
            pressure: Some(pressure),
            tilt,
            rotation: self.orientation.map(|(_, _, twist)| finite(twist).rem_euclid(360.0) % 360.0),
            barrel: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tilted(azimuth: f64, altitude: f64) -> (f64, f64) {
        let raw = RawWintab { orientation: Some((azimuth, altitude, 0.0)), ..Default::default() };
        raw.sample().tilt.unwrap_or((f64::NAN, f64::NAN))
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1
    }

    #[test]
    fn pressure_is_contact_and_the_inverted_bit_is_the_eraser() {
        let pen = RawWintab { pressure: 0.5, inverted: true, ..Default::default() }.sample();
        assert_eq!((pen.pressure, pen.in_contact, pen.tool), (Some(0.5), true, PenTool::Eraser));
        let pen = RawWintab::default().sample();
        assert_eq!((pen.in_contact, pen.tool), (false, PenTool::Tip));
        assert_eq!((pen.tilt, pen.rotation), (None, None), "a pressure-only device");
    }

    #[test]
    fn azimuth_and_altitude_become_the_tilt_of_the_other_platforms() {
        assert!(near(tilted(0.0, 90.0), (0.0, 0.0)));
        assert!(near(tilted(0.0, 45.0), (0.0, -45.0)), "toward the top");
        assert!(near(tilted(90.0, 45.0), (45.0, 0.0)), "to the right");
        assert!(near(tilted(180.0, 45.0), (0.0, 45.0)), "toward the user");
        assert!(near(tilted(270.0, 45.0), (-45.0, 0.0)), "to the left");
    }

    #[test]
    fn a_drivers_nonsense_stays_in_range() {
        let raw = RawWintab {
            pressure: f64::NAN,
            orientation: Some((f64::INFINITY, -1000.0, -90.0)),
            inverted: false,
        };
        let pen = raw.sample();
        assert_eq!((pen.pressure, pen.rotation), (Some(0.0), Some(270.0)));
        assert!(pen.tilt.is_some_and(|(x, y)| x.abs() <= 90.0 && y.abs() <= 90.0));
    }
}
