//! Sums written where a number goes: `1920/3`, `(50+10)*1.5` or, over the number there was, `*2`.

/// The longest text that is read, in characters, and how deep its brackets and signs may go.
const LONGEST: usize = 256;
const DEEPEST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Number(f64),
    Plus,
    Minus,
    Times,
    Over,
    Open,
    Close,
}

/// What `text` comes to, written where there was `was`.
///
/// One that starts by multiplying or dividing goes on from `was`. Units and spaces say nothing, but
/// two numbers with only those between them mean nothing either, like all that is not a sum.
pub fn read(text: &str, was: f64) -> Option<f64> {
    let mut parts = parts(text)?;
    if let Some(Part::Times | Part::Over) = parts.last() {
        parts.push(Part::Number(was));
    }
    let sum = added(&mut parts, DEEPEST)?;
    (parts.is_empty() && sum.is_finite()).then_some(sum)
}

/// The parts of a sum, the first of them last.
fn parts(text: &str) -> Option<Vec<Part>> {
    if text.chars().count() > LONGEST {
        return None;
    }
    let (mut parts, mut rest) = (Vec::new(), text);
    while let Some(next) = rest.chars().next() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        if digits > 0 {
            let (number, after) = rest.split_at(digits);
            parts.push(Part::Number(number.parse().ok()?));
            rest = after;
            continue;
        }
        match next {
            '+' => parts.push(Part::Plus),
            '-' | '−' => parts.push(Part::Minus),
            '*' | '×' => parts.push(Part::Times),
            '/' | '÷' => parts.push(Part::Over),
            '(' => parts.push(Part::Open),
            ')' => parts.push(Part::Close),
            '%' | '°' => {}
            _ if next.is_alphabetic() || next.is_whitespace() => {}
            _ => return None,
        }
        rest = rest.strip_prefix(next)?;
    }
    parts.reverse();
    Some(parts)
}

/// Takes what is added and taken away, `deep` more brackets and signs at most.
fn added(parts: &mut Vec<Part>, deep: usize) -> Option<f64> {
    let mut sum = multiplied(parts, deep)?;
    while let Some(sign) = parts.pop_if(|p| matches!(p, Part::Plus | Part::Minus)) {
        let next = multiplied(parts, deep)?;
        sum += if sign == Part::Minus { -next } else { next };
    }
    Some(sum)
}

fn multiplied(parts: &mut Vec<Part>, deep: usize) -> Option<f64> {
    let mut product = one(parts, deep)?;
    while let Some(sign) = parts.pop_if(|p| matches!(p, Part::Times | Part::Over)) {
        let next = one(parts, deep)?;
        product = if sign == Part::Over {
            product / next
        } else {
            product * next
        };
        // what has no end stays without one, also where it would be divided by it later
        if !product.is_finite() {
            return None;
        }
    }
    Some(product)
}

/// A number, with its sign, or what is in brackets.
fn one(parts: &mut Vec<Part>, deep: usize) -> Option<f64> {
    let inside = deep.checked_sub(1)?;
    match parts.pop()? {
        Part::Number(number) => Some(number),
        Part::Plus => one(parts, inside),
        Part::Minus => one(parts, inside).map(|v| -v),
        Part::Open => {
            let sum = added(parts, inside)?;
            (parts.pop()? == Part::Close).then_some(sum)
        }
        Part::Times | Part::Over | Part::Close => None,
    }
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn sums_follow_the_order_of_arithmetic() {
        for (text, is) in [
            ("42", 42.0),
            ("2+3*4", 14.0),
            ("20-5-3", 12.0),
            ("64/4/2", 8.0),
            ("(2+3)*(4-1)", 15.0),
            ("-(4+1)", -5.0),
            ("3 - -2", 5.0),
            (".5+1.", 1.5),
            ("6×7÷2", 21.0),
        ] {
            assert_eq!(read(text, 9.0), Some(is), "{text}");
        }
    }

    #[test]
    fn it_goes_on_from_the_number_there_was_when_it_starts_by_multiplying_or_dividing() {
        assert_eq!(read("*2", 150.0), Some(300.0));
        assert_eq!(read(" /3 + 1", 300.0), Some(101.0));
        assert_eq!(
            read("-10", 50.0),
            Some(-10.0),
            "that is a number below zero"
        );
        assert_eq!(read("*2", f64::NAN), None);
    }

    #[test]
    fn units_say_nothing_and_do_not_join_two_numbers() {
        assert_eq!(read("-6 dB", 0.0), Some(-6.0));
        assert_eq!(read("1920 px / 2", 0.0), Some(960.0));
        assert_eq!(read("90° + 50%", 0.0), Some(140.0));
        for text in ["10 x 20", "10x20", "1e3", "1920 1080", "50% 2"] {
            assert_eq!(read(text, 0.0), None, "{text}");
        }
    }

    #[test]
    fn what_is_no_sum_is_nothing() {
        for text in [
            "", "  ", "px", "2*", "*", "(1+2", "1+2)", "()", "1..2", "2**3", "1,5", "1/0", "0/0",
            "1/(1/0)", "#4",
        ] {
            assert_eq!(read(text, 7.0), None, "{text:?}");
        }
        assert_eq!(read(&"9".repeat(300), 0.0), None);
        assert_eq!(
            read(&format!("{}1{}", "(".repeat(90), ")".repeat(90)), 0.0),
            None
        );
        assert_eq!(read(&format!("{}1", "-".repeat(90)), 0.0), None);
    }
}
