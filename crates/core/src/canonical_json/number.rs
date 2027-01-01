use super::{CanonicalJsonError, MAX_INTEGER};

/// The canonical form of `literal`, which the parser has checked against the JSON grammar.
/// `integer` says that it has no fraction and no exponent.
pub(super) fn canonical(literal: &str, integer: bool) -> Result<String, CanonicalJsonError> {
    if integer {
        // Too many digits for a `u64` is out of range as well.
        let magnitude = literal.trim_start_matches('-').parse::<u64>();
        if !magnitude.is_ok_and(|n| n <= MAX_INTEGER) {
            return Err(CanonicalJsonError::IntegerOutOfRange);
        }
        return Ok(if literal == "-0" { "0" } else { literal }.to_owned());
    }
    match literal.parse::<f64>() {
        Ok(value) if value.is_finite() => Ok(format(value)),
        _ => Err(CanonicalJsonError::NumberOutOfRange),
    }
}

/// `Number::toString` of ECMAScript for a finite value.
fn format(value: f64) -> String {
    if value == 0.0 {
        // Both zeros.
        return "0".to_owned();
    }
    let scientific = shortest(value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or_default();
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();

    let sign = if value < 0.0 { "-" } else { "" };
    let body = match exponent {
        0..=20 => {
            let whole = usize::try_from(exponent).unwrap_or_default() + 1;
            match digits.split_at_checked(whole) {
                Some((whole, "")) => whole.to_owned(),
                Some((whole, fraction)) => format!("{whole}.{fraction}"),
                None => format!("{digits:0<whole$}"),
            }
        }
        -6..=-1 => {
            let zeros = usize::try_from(-exponent - 1).unwrap_or_default();
            format!("0.{}{digits}", "0".repeat(zeros))
        }
        _ => format!("{mantissa}e{exponent:+}"),
    };
    format!("{sign}{body}")
}

/// The shortest digits that read back as `value`, as in `1.25e-7`. Of two equally close forms,
/// RFC 8785 takes the one with an even last digit.
fn shortest(value: f64) -> String {
    let shortest = format!("{value:e}");
    let digits = shortest
        .bytes()
        .take_while(|byte| *byte != b'e')
        .filter(u8::is_ascii_digit)
        .count();
    // `{:e}` rounds such a tie up. An explicit precision rounds it to even, but can miss a
    // value whose neighbours are unevenly spaced (a power of two).
    let even = format!("{value:.*e}", digits.saturating_sub(1));
    if even.parse() == Ok(value) {
        even
    } else {
        shortest
    }
}
