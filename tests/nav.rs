//! Search-hit navigation (F3 / Shift+F3) and go-to-line (Ctrl+G):
//! pure index stepping with wrap-around, line-number parsing/clamping and the
//! horizontal reveal arithmetic.

use logsight::nav::{self, GotoError};

#[test]
fn next_match_walks_forward_and_wraps() {
    assert_eq!(nav::next_match(None, 4), Some(0));
    assert_eq!(nav::next_match(Some(0), 4), Some(1));
    assert_eq!(nav::next_match(Some(1), 4), Some(2));
    assert_eq!(nav::next_match(Some(2), 4), Some(3));
    assert_eq!(nav::next_match(Some(3), 4), Some(0), "last -> first");
}

#[test]
fn prev_match_walks_backward_and_wraps() {
    assert_eq!(nav::prev_match(None, 4), Some(3), "no current -> last");
    assert_eq!(nav::prev_match(Some(0), 4), Some(3), "first -> last");
    assert_eq!(nav::prev_match(Some(1), 4), Some(0));
    assert_eq!(nav::prev_match(Some(3), 4), Some(2));
}

#[test]
fn single_and_empty_hit_lists_are_safe() {
    assert_eq!(nav::next_match(None, 1), Some(0));
    assert_eq!(nav::next_match(Some(0), 1), Some(0));
    assert_eq!(nav::prev_match(None, 1), Some(0));
    assert_eq!(nav::prev_match(Some(0), 1), Some(0));

    assert_eq!(nav::next_match(None, 0), None);
    assert_eq!(nav::next_match(Some(3), 0), None);
    assert_eq!(nav::prev_match(None, 0), None);
    assert_eq!(nav::prev_match(Some(3), 0), None);
}

#[test]
fn stale_out_of_range_current_index_is_clamped() {
    // Defensive: a stale position can never index out of bounds or panic.
    assert_eq!(nav::next_match(Some(9), 4), Some(0));
    assert_eq!(nav::prev_match(Some(9), 4), Some(2));
}

#[test]
fn line_numbers_parse_one_based_into_zero_based_indexes() {
    assert_eq!(nav::parse_line_number("1", 100), Ok(0));
    assert_eq!(nav::parse_line_number("42", 100), Ok(41));
    assert_eq!(nav::parse_line_number("100", 100), Ok(99));
    assert_eq!(nav::parse_line_number("  7  ", 100), Ok(6));
    assert_eq!(nav::parse_line_number("007", 100), Ok(6));
}

#[test]
fn line_numbers_past_the_end_clamp_to_the_last_line() {
    assert_eq!(nav::parse_line_number("101", 100), Ok(99));
    assert_eq!(nav::parse_line_number("999999", 100), Ok(99));
    // Huge input saturates instead of overflowing or panicking.
    assert_eq!(
        nav::parse_line_number("99999999999999999999999999999999999999", 10),
        Ok(9)
    );
    assert_eq!(nav::parse_line_number("5", 1), Ok(0));
}

#[test]
fn zero_negative_and_non_numeric_input_is_rejected() {
    assert_eq!(nav::parse_line_number("0", 100), Err(GotoError::Zero));
    assert_eq!(nav::parse_line_number("000", 100), Err(GotoError::Zero));
    assert_eq!(
        nav::parse_line_number("-3", 100),
        Err(GotoError::NotANumber)
    );
    assert_eq!(
        nav::parse_line_number("+3", 100),
        Err(GotoError::NotANumber)
    );
    assert_eq!(
        nav::parse_line_number("abc", 100),
        Err(GotoError::NotANumber)
    );
    assert_eq!(
        nav::parse_line_number("12x", 100),
        Err(GotoError::NotANumber)
    );
    assert_eq!(
        nav::parse_line_number("1.5", 100),
        Err(GotoError::NotANumber)
    );
    assert_eq!(nav::parse_line_number("", 100), Err(GotoError::Empty));
    assert_eq!(nav::parse_line_number("   ", 100), Err(GotoError::Empty));
}

#[test]
fn there_is_nothing_to_jump_to_without_lines() {
    for input in ["", "0", "abc", "1", "999"] {
        assert_eq!(
            nav::parse_line_number(input, 0),
            Err(GotoError::NoLines),
            "input {input:?}"
        );
    }
}

#[test]
fn horizontal_reveal_keeps_visible_matches_put() {
    let (w, glyph) = (400.0f32, 8.0f32);
    // Already comfortably inside [offset, offset + visible] -> unchanged.
    assert_eq!(nav::reveal_x(0.0, 100.0, w, glyph), 0.0);
    assert_eq!(nav::reveal_x(50.0, 100.0, w, glyph), 50.0);
    assert_eq!(nav::reveal_x(50.0, 430.0, w, glyph), 50.0);
}

#[test]
fn horizontal_reveal_scrolls_a_far_right_match_into_view() {
    let (w, glyph) = (400.0f32, 8.0f32);
    // 1000 px into the content: placed at a quarter of the viewport.
    let off = nav::reveal_x(0.0, 1000.0, w, glyph);
    assert_eq!(off, 1000.0 - w * 0.25);
    let left = off + glyph * 2.0;
    let right = off + w - glyph * 2.0;
    assert!(1000.0 >= left && 1000.0 <= right);
}

#[test]
fn horizontal_reveal_scrolls_back_for_a_match_left_of_the_view() {
    let (w, glyph) = (400.0f32, 8.0f32);
    assert_eq!(nav::reveal_x(900.0, 100.0, w, glyph), 0.0);
    // Match sits right under the fixed gutter: nudge left to give it margin.
    assert_eq!(nav::reveal_x(50.0, 54.0, w, glyph), 0.0);
}

#[test]
fn horizontal_reveal_is_defensive_about_bad_geometry() {
    assert_eq!(nav::reveal_x(f32::NAN, 10.0, 400.0, 8.0), 0.0);
    assert_eq!(nav::reveal_x(20.0, f32::NAN, 400.0, 8.0), 20.0);
    assert_eq!(nav::reveal_x(20.0, 30.0, 0.0, 8.0), 20.0);
}
