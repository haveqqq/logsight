//! Search-hit navigation and go-to-line helpers.
//!
//! Kept free of egui so the decisions — which hit comes next, what a typed line
//! number means, where the view should scroll sideways — are unit-testable
//! without a window. `main.rs` owns the state and drawing.

/// Index of the next hit in a list of `len` hits, wrapping past the end.
/// `None` (no hit visited yet) starts at the first one; an empty list has no
/// next hit.
pub fn next_match(current: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        None => 0,
        Some(i) => (i.min(len - 1) + 1) % len,
    })
}

/// Index of the previous hit, wrapping before the first one to the last.
/// `None` (no hit visited yet) starts at the last one.
pub fn prev_match(current: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        None => len - 1,
        Some(i) => (i.min(len - 1) + len - 1) % len,
    })
}

/// Why a typed line number could not be turned into a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GotoError {
    /// Nothing typed (or only whitespace).
    Empty,
    /// Not a plain decimal integer (negative, fractional, letters, `+3`, …).
    NotANumber,
    /// The number zero: lines are 1-based.
    Zero,
    /// The file has no indexed lines yet, so no line number is valid.
    NoLines,
}

/// Parse a 1-based line number typed by the user into a 0-based line index.
///
/// Whitespace around the number is ignored. `0`, negative and non-numeric
/// input is rejected; a number past the end is clamped to the last line
/// (`total_lines - 1`) instead of being an error.
pub fn parse_line_number(input: &str, total_lines: usize) -> Result<usize, GotoError> {
    if total_lines == 0 {
        return Err(GotoError::NoLines);
    }
    let s = input.trim();
    if s.is_empty() {
        return Err(GotoError::Empty);
    }
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(GotoError::NotANumber);
    }
    // Accumulate with saturation: a 40-digit paste clamps to the last line
    // instead of overflowing.
    let mut n: usize = 0;
    for b in s.bytes() {
        n = n.saturating_mul(10).saturating_add((b - b'0') as usize);
    }
    if n == 0 {
        return Err(GotoError::Zero);
    }
    Ok((n - 1).min(total_lines - 1))
}

/// Horizontal scroll offset (content x, in points) that makes `x` visible
/// inside the content viewport `visible_w` points wide.
///
/// A `x` already inside the viewport (with a two-cell margin) keeps the
/// current offset; otherwise the view scrolls so `x` lands about a quarter of
/// the way in from the left. The caller still clamps the result to the
/// scrollable range.
pub fn reveal_x(offset: f32, x: f32, visible_w: f32, glyph_w: f32) -> f32 {
    if !offset.is_finite() {
        return 0.0;
    }
    if !x.is_finite() || visible_w <= 0.0 {
        return offset.max(0.0);
    }
    let margin = glyph_w.max(0.0) * 2.0;
    let left = offset + margin;
    let right = offset + visible_w - margin;
    if x < left || x > right {
        (x - visible_w * 0.25).max(0.0)
    } else {
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepping_wraps_both_ways() {
        assert_eq!(next_match(Some(2), 3), Some(0));
        assert_eq!(prev_match(Some(0), 3), Some(2));
        assert_eq!(next_match(None, 0), None);
    }

    #[test]
    fn typed_lines_clamp_but_reject_garbage() {
        assert_eq!(parse_line_number("50", 10), Ok(9));
        assert_eq!(parse_line_number("abc", 10), Err(GotoError::NotANumber));
        assert_eq!(parse_line_number("0", 10), Err(GotoError::Zero));
        assert_eq!(parse_line_number("1", 0), Err(GotoError::NoLines));
    }
}
