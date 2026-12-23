//! How a number is written, read back, and applied while being edited.
//!
//! Used by [`crate::DragValue`], [`crate::Slider`], and [`crate::RangeSlider`].

use alloc::borrow::Cow;
use alloc::sync::Arc;
use core::ops::RangeInclusive;

use crate::{Atoms, IntoAtoms, MINUS_CHAR_STR, emath};

/// Formats a value for display, given the range of decimals it may show.
pub type NumFormatter<'a> = Arc<dyn 'a + Fn(f64, RangeInclusive<usize>) -> String>;

/// Parses what the user typed, returning `None` if it is not a number.
pub type NumParser<'a> = Arc<dyn 'a + Fn(&str) -> Option<f64>>;

// ----------------------------------------------------------------------------

/// How a number is written, read back, and applied while being edited.
///
/// Owned by [`crate::DragValue`], and by [`crate::Slider`] and [`crate::RangeSlider`]
/// for the numbers they show beside the rail.
#[derive(Clone)]
pub struct ValueFormat<'a> {
    /// Shown before the number, e.g. `"x: "`.
    pub prefix: Atoms<'a>,

    /// Shown after the number, e.g. a unit.
    pub suffix: Atoms<'a>,

    /// Show at least this many decimals.
    pub min_decimals: usize,

    /// Show at most this many decimals, and round values to it.
    pub max_decimals: Option<usize>,

    /// Turns a value into text. Default: [`crate::style::NumberFormatter`].
    pub custom_formatter: Option<NumFormatter<'a>>,

    /// Turns text back into a value. Default: accepts plain decimal numbers.
    pub custom_parser: Option<NumParser<'a>>,

    /// Apply each keystroke while typing, rather than on enter.
    pub update_while_editing: bool,
}

impl Default for ValueFormat<'_> {
    fn default() -> Self {
        Self {
            prefix: Atoms::default(),
            suffix: Atoms::default(),
            min_decimals: 0,
            max_decimals: None,
            custom_formatter: None,
            custom_parser: None,
            update_while_editing: true,
        }
    }
}

impl<'a> ValueFormat<'a> {
    /// Show a prefix before the number, e.g. "x: ".
    ///
    /// Goes in front of any prefix already set, so `.prefix("b").prefix("a")` shows `ab`.
    #[inline]
    pub fn prefix(mut self, prefix: impl IntoAtoms<'a>) -> Self {
        self.prefix.extend_left(prefix.into_atoms());
        self
    }

    /// Add a suffix to the number, this can be e.g. a unit ("°" or " m").
    ///
    /// Goes after any suffix already set, so `.suffix("a").suffix("b")` shows `ab`.
    #[inline]
    pub fn suffix(mut self, suffix: impl IntoAtoms<'a>) -> Self {
        self.suffix.extend_right(suffix.into_atoms());
        self
    }

    /// Set a minimum number of decimals to display.
    #[inline]
    pub fn min_decimals(mut self, min_decimals: usize) -> Self {
        self.min_decimals = min_decimals;
        self
    }

    /// Set a maximum number of decimals to display.
    /// Values will also be rounded to this number of decimals.
    #[inline]
    pub fn max_decimals(mut self, max_decimals: usize) -> Self {
        self.max_decimals = Some(max_decimals);
        self
    }

    /// Set the maximum number of decimals to display, or `None` to let the widget pick.
    ///
    /// Values will also be rounded to this number of decimals when it is set.
    #[inline]
    pub fn max_decimals_opt(mut self, max_decimals: Option<usize>) -> Self {
        self.max_decimals = max_decimals;
        self
    }

    /// Set an exact number of decimals to display.
    /// Values will also be rounded to this number of decimals.
    #[inline]
    pub fn fixed_decimals(mut self, num_decimals: usize) -> Self {
        self.min_decimals = num_decimals;
        self.max_decimals = Some(num_decimals);
        self
    }

    /// Set custom formatter defining how numbers are converted into text.
    ///
    /// A custom formatter takes a `f64` for the numeric value and a `RangeInclusive<usize>` representing
    /// the decimal range i.e. minimum and maximum number of decimal places shown.
    ///
    /// See also: [`Self::custom_parser`]
    pub fn custom_formatter(
        mut self,
        formatter: impl 'a + Fn(f64, RangeInclusive<usize>) -> String,
    ) -> Self {
        self.custom_formatter = Some(Arc::new(formatter));
        self
    }

    /// Set custom parser defining how the text input is parsed into a number.
    ///
    /// A custom parser takes an `&str` to parse into a number and returns a `f64` if it was successfully parsed
    /// or `None` otherwise.
    ///
    /// See also: [`Self::custom_formatter`]
    #[inline]
    pub fn custom_parser(mut self, parser: impl 'a + Fn(&str) -> Option<f64>) -> Self {
        self.custom_parser = Some(Arc::new(parser));
        self
    }

    /// Set `custom_formatter` and `custom_parser` to display and parse numbers as binary integers. Floating point
    /// numbers are *not* supported.
    ///
    /// `min_width` specifies the minimum number of displayed digits; if the number is shorter than this, it will be
    /// prefixed with additional 0s to match `min_width`.
    ///
    /// If `twos_complement` is true, negative values will be displayed as the 2's complement representation. Otherwise
    /// they will be prefixed with a '-' sign.
    ///
    /// # Panics
    ///
    /// Panics if `min_width` is 0.
    pub fn binary(self, min_width: usize, twos_complement: bool) -> Self {
        assert!(
            0 < min_width,
            "ValueFormat::binary: `min_width` must be greater than 0"
        );
        if twos_complement {
            self.custom_formatter(move |n, _| format!("{:0>min_width$b}", n as i64))
        } else {
            self.custom_formatter(move |n, _| {
                let sign = if n < 0.0 { MINUS_CHAR_STR } else { "" };
                format!("{sign}{:0>min_width$b}", n.abs() as i64)
            })
        }
        .custom_parser(|s| i64::from_str_radix(s, 2).map(|n| n as f64).ok())
    }

    /// Set `custom_formatter` and `custom_parser` to display and parse numbers as octal integers. Floating point
    /// numbers are *not* supported.
    ///
    /// `min_width` specifies the minimum number of displayed digits; if the number is shorter than this, it will be
    /// prefixed with additional 0s to match `min_width`.
    ///
    /// If `twos_complement` is true, negative values will be displayed as the 2's complement representation. Otherwise
    /// they will be prefixed with a '-' sign.
    ///
    /// # Panics
    ///
    /// Panics if `min_width` is 0.
    pub fn octal(self, min_width: usize, twos_complement: bool) -> Self {
        assert!(
            0 < min_width,
            "ValueFormat::octal: `min_width` must be greater than 0"
        );
        if twos_complement {
            self.custom_formatter(move |n, _| format!("{:0>min_width$o}", n as i64))
        } else {
            self.custom_formatter(move |n, _| {
                let sign = if n < 0.0 { MINUS_CHAR_STR } else { "" };
                format!("{sign}{:0>min_width$o}", n.abs() as i64)
            })
        }
        .custom_parser(|s| i64::from_str_radix(s, 8).map(|n| n as f64).ok())
    }

    /// Set `custom_formatter` and `custom_parser` to display and parse numbers as hexadecimal integers. Floating point
    /// numbers are *not* supported.
    ///
    /// `min_width` specifies the minimum number of displayed digits; if the number is shorter than this, it will be
    /// prefixed with additional 0s to match `min_width`.
    ///
    /// If `twos_complement` is true, negative values will be displayed as the 2's complement representation. Otherwise
    /// they will be prefixed with a '-' sign.
    ///
    /// # Panics
    ///
    /// Panics if `min_width` is 0.
    pub fn hexadecimal(self, min_width: usize, twos_complement: bool, upper: bool) -> Self {
        assert!(
            0 < min_width,
            "ValueFormat::hexadecimal: `min_width` must be greater than 0"
        );
        match (twos_complement, upper) {
            (true, true) => {
                self.custom_formatter(move |n, _| format!("{:0>min_width$X}", n as i64))
            }
            (true, false) => {
                self.custom_formatter(move |n, _| format!("{:0>min_width$x}", n as i64))
            }
            (false, true) => self.custom_formatter(move |n, _| {
                let sign = if n < 0.0 { MINUS_CHAR_STR } else { "" };
                format!("{sign}{:0>min_width$X}", n.abs() as i64)
            }),
            (false, false) => self.custom_formatter(move |n, _| {
                let sign = if n < 0.0 { MINUS_CHAR_STR } else { "" };
                format!("{sign}{:0>min_width$x}", n.abs() as i64)
            }),
        }
        .custom_parser(|s| i64::from_str_radix(s, 16).map(|n| n as f64).ok())
    }

    /// Update the value on each key press when text-editing the value.
    ///
    /// Default: `true`.
    /// If `false`, the value will only be updated when user presses enter or deselects the value.
    #[inline]
    pub fn update_while_editing(mut self, update: bool) -> Self {
        self.update_while_editing = update;
        self
    }

    /// Rounds `value` to `max_decimals`, if set.
    pub fn round(&self, value: f64) -> f64 {
        match self.max_decimals {
            Some(max_decimals) => emath::round_to_decimals(value, max_decimals),
            None => value,
        }
    }
}

// ----------------------------------------------------------------------------

fn between_digits(text: &str, at: usize) -> bool {
    let (before, after) = (&text[..at], &text[at + 1..]);
    before.ends_with(|c: char| c.is_ascii_digit())
        && after.starts_with(|c: char| c.is_ascii_digit())
}

/// The position of `mark` in `text`, if it is there once, between two digits.
fn single_mark(text: &str, mark: char) -> Option<usize> {
    let at = text.find(mark)?;
    (text.rfind(mark) == Some(at) && between_digits(text, at)).then_some(at)
}

/// Shows a number written with `.` with `separator` instead: `1.5 mm` becomes `1,5 mm`.
///
/// Text that is not one plain number, such as `1.2.3` or `(1.5, 2)`, stays as it is.
pub(crate) fn localize_decimals(mut text: String, separator: char) -> String {
    if separator != '.'
        && !text.contains(separator)
        && let Some(at) = single_mark(&text, '.')
    {
        text.replace_range(at..=at, separator.encode_utf8(&mut [0; 4]));
    }
    text
}

/// Turns what was typed where `separator` marks the decimals into the spelling with `.` that
/// parsers read: `1,5` and `1.234,5` become `1.5` and `1234.5`. A `.` typed on its own is a
/// decimal mark too, as number pads give it.
pub(crate) fn canonical_decimals(text: &str, separator: char) -> Cow<'_, str> {
    if separator == '.' || !separator.is_ascii() || text.contains(['(', ';']) {
        return Cow::Borrowed(text);
    }
    let Some(at) = text
        .find(separator)
        .filter(|at| text.rfind(separator) == Some(*at))
    else {
        return Cow::Borrowed(text);
    };
    let (before, decimals) = (&text[..at], &text[at + 1..]);
    let number_at = before
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
    let (lead, whole) = before.split_at(number_at);
    if lead.contains('.')
        || decimals.contains('.')
        || decimals.starts_with(' ')
        || !is_grouped(whole)
    {
        return Cow::Borrowed(text);
    }
    Cow::Owned(format!("{lead}{}.{decimals}", whole.replace('.', "")))
}

/// Whether the points of a whole number, if any, set its thousands apart: `1.234.567`.
fn is_grouped(whole: &str) -> bool {
    let mut groups = whole.split('.');
    let first = groups.next().unwrap_or_default().len();
    let mut rest = groups.peekable();
    rest.peek().is_none() || ((1..=3).contains(&first) && rest.all(|group| group.len() == 3))
}

#[cfg(test)]
mod tests {
    use super::{canonical_decimals, localize_decimals};

    #[test]
    fn decimals_are_shown_with_the_separator_of_the_region() {
        let show = |text: &str| localize_decimals(text.to_owned(), ',');
        assert_eq!(show("1.5"), "1,5");
        assert_eq!(show("−0.25 mm"), "−0,25 mm");
        assert_eq!(show("12"), "12");
        assert_eq!(show("1.2.3"), "1.2.3");
        assert_eq!(show("(1.5, 2)"), "(1.5, 2)");
        assert_eq!(localize_decimals("1.5".to_owned(), '.'), "1.5");
    }

    #[test]
    fn decimals_are_read_with_either_separator() {
        let read = |text| canonical_decimals(text, ',').into_owned();
        assert_eq!(read("1,5"), "1.5");
        assert_eq!(read(",5"), ".5");
        assert_eq!(read("1.5"), "1.5");
        assert_eq!(read("1.234,5"), "1234.5");
        assert_eq!(read("−1.234.567,5"), "−1234567.5");
        assert_eq!(read("1,5 mm"), "1.5 mm");
        // Never a different number: what is not clear stays as typed, for the parser to refuse.
        assert_eq!(read("1.5,2"), "1.5,2");
        assert_eq!(read("1.5+2,5"), "1.5+2,5");
        assert_eq!(read("max(1,2)"), "max(1,2)");
        assert_eq!(read("1,2,3"), "1,2,3");
        assert_eq!(canonical_decimals("1,5", '.'), "1,5");
    }
}
