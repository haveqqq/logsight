//! Follow-tail state machine: when the view stays glued to the bottom, when a
//! user scroll pauses it, and how many lines arrived while it was paused.
//!
//! The one rule that keeps this simple: *never* infer "the user scrolled" from
//! a frame-to-frame offset delta. Content growth moves the end of the scroll
//! range (`max_offset`) while the offset itself stays put, and re-filtering can
//! move both, so a delta cannot tell those apart. The only stable question is
//! "is the viewport still at the bottom?" — growth while pinned keeps it there,
//! a wheel/trackpad nudge up moves it away, and a filter change is absorbed by
//! `stick_to_bottom` so the answer stays "at the bottom".
//!
//! The UI then only has to do what this state says: stick when [`pinned`],
//! jump to the end when [`FollowState::take_resume`] fires, and draw the
//! "N new lines" affordance when [`FollowState::button_visible`].
//!
//! [`pinned`]: FollowState::pinned

/// Rows of slack when deciding whether the viewport is at the bottom. One row
/// absorbs fractional row heights and trackpad momentum settling on the last
/// pixel, without treating "scrolled halfway up one screen" as still at the
/// bottom.
const BOTTOM_SLACK_ROWS: f32 = 1.0;

#[derive(Debug, Clone)]
pub struct FollowState {
    /// Lines the index currently holds (never the filtered subset).
    total: usize,
    /// Lines the user has actually been shown. Frozen while paused, so
    /// `total - seen` is exactly the number of unseen lines.
    seen: usize,
    /// The user scrolled away from the bottom; do not auto-scroll any more.
    paused: bool,
    /// The next frame must jump to the very bottom (button click, truncation).
    resume: bool,
    /// A truncation/rotation happened and the UI should say so.
    truncation: bool,
}

impl Default for FollowState {
    fn default() -> Self {
        Self::new(0)
    }
}

impl FollowState {
    /// Start following a file that currently has `total_lines` indexed lines.
    pub fn new(total_lines: usize) -> Self {
        FollowState {
            total: total_lines,
            seen: total_lines,
            paused: false,
            resume: false,
            truncation: false,
        }
    }

    /// Lines that arrived since the view paused at the bottom.
    pub fn new_lines(&self) -> usize {
        if self.paused {
            self.total.saturating_sub(self.seen)
        } else {
            0
        }
    }

    /// The view should stay glued to the bottom.
    pub fn pinned(&self) -> bool {
        !self.paused
    }

    /// The user scrolled up and there is something new below: show "N new".
    pub fn button_visible(&self) -> bool {
        self.paused && self.new_lines() > 0
    }

    /// The index now holds `total` lines. Returns how many were added.
    ///
    /// A shrinking total means the index was rebuilt for a shorter file
    /// (truncation/rotation that the length check missed); treat it as one.
    pub fn on_grow(&mut self, total: usize) -> usize {
        if total < self.total {
            self.on_truncate();
            return 0;
        }
        let added = total - self.total;
        self.total = total;
        added
    }

    /// Frame geometry of the scroll area that was just drawn: is the viewport
    /// at the bottom? `max_offset` is `content_height - viewport_height`.
    ///
    /// Called once per frame; it is the only place that can pause or resume.
    pub fn on_scroll(&mut self, offset: f32, max_offset: f32, row_height: f32) {
        let slack = row_height.max(1.0) * BOTTOM_SLACK_ROWS;
        let at_bottom = max_offset <= 0.0 || offset >= max_offset - slack;
        if at_bottom {
            if self.paused {
                // The user scrolled back down themselves. Ask for one exact
                // landing on the last pixel: egui only keeps a view stuck to
                // the bottom while the offset is exactly `max_offset`.
                self.paused = false;
                self.resume = true;
            }
            self.seen = self.total;
        } else if !self.paused {
            self.paused = true;
            // `seen` keeps its value: everything up to it was on screen when
            // the user left the bottom, the rest counts as new.
        }
    }

    /// File got shorter (truncated or rotated): drop every counter, show the
    /// notice, and follow whatever the new file grows into.
    pub fn on_truncate(&mut self) {
        self.total = 0;
        self.seen = 0;
        self.paused = false;
        self.resume = true;
        self.truncation = true;
    }

    /// The user asked to look somewhere else — a click on the density map, a
    /// `--goto` line. That is the same thing as scrolling up: stop sticking to
    /// the bottom, without inventing unseen lines.
    pub fn on_jump(&mut self) {
        if !self.paused {
            self.paused = true;
            self.seen = self.total;
        }
    }

    /// "Jump to the newest line" — the button click or re-enabling follow.
    pub fn request_resume(&mut self) {
        self.paused = false;
        self.seen = self.total;
        self.resume = true;
    }

    /// One-shot: should the view scroll to the very bottom this frame?
    pub fn take_resume(&mut self) -> bool {
        std::mem::take(&mut self.resume)
    }

    /// One-shot: should the truncation notice be shown?
    pub fn take_truncation(&mut self) -> bool {
        std::mem::take(&mut self.truncation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: f32 = 20.0;
    const VIEWPORT: f32 = 400.0;

    /// Scroll range of a file with `lines` rows in a 400 px viewport.
    fn max_of(lines: usize) -> f32 {
        (lines as f32 * ROW - VIEWPORT).max(0.0)
    }

    /// At the bottom of `lines` rows.
    fn bottom(f: &mut FollowState, lines: usize) {
        f.on_scroll(max_of(lines), max_of(lines), ROW);
    }

    #[test]
    fn growth_while_pinned_stays_pinned() {
        let mut f = FollowState::new(100);
        assert_eq!(f.on_grow(103), 3);
        bottom(&mut f, 103);
        assert!(f.pinned());
        assert!(!f.button_visible());
        assert_eq!(f.new_lines(), 0);
    }

    #[test]
    fn scrolling_up_pauses_and_counts_later_growth() {
        let mut f = FollowState::new(100);
        f.on_scroll(0.0, max_of(100), ROW);
        assert!(!f.pinned());
        assert!(!f.button_visible(), "nothing new yet");
        assert_eq!(f.on_grow(104), 4);
        assert_eq!(f.on_grow(110), 6);
        assert_eq!(f.new_lines(), 10);
        assert!(f.button_visible());
    }

    #[test]
    fn pause_excludes_lines_already_on_screen() {
        let mut f = FollowState::new(100);
        bottom(&mut f, 100);
        f.on_grow(130); // arrived while pinned: shown at the bottom
        bottom(&mut f, 130);
        f.on_scroll(200.0, max_of(130), ROW); // now scroll away
        assert_eq!(f.new_lines(), 0);
        f.on_grow(135);
        assert_eq!(f.new_lines(), 5);
    }

    #[test]
    fn growth_in_the_same_frame_as_the_scroll_still_counts() {
        let mut f = FollowState::new(100);
        bottom(&mut f, 100);
        assert_eq!(f.on_grow(105), 5);
        // The wheel was handled after the index grew: the 5 new rows never
        // reached the screen, so they are pending, not seen.
        f.on_scroll(200.0, max_of(105), ROW);
        assert!(!f.pinned());
        assert_eq!(f.new_lines(), 5);
    }

    #[test]
    fn one_row_of_slack_is_still_the_bottom() {
        let mut f = FollowState::new(100);
        let max = max_of(100);
        f.on_scroll(max - ROW * 0.99, max, ROW);
        assert!(f.pinned());
        f.on_scroll(max - ROW * 2.0, max, ROW);
        assert!(!f.pinned());
    }

    #[test]
    fn content_that_fits_is_always_the_bottom() {
        let mut f = FollowState::new(5);
        f.on_scroll(0.0, -120.0, ROW); // content shorter than the viewport
        assert!(f.pinned());
        assert!(!f.button_visible());
    }

    #[test]
    fn scrolling_back_down_resumes_without_a_click() {
        let mut f = FollowState::new(100);
        f.on_scroll(0.0, max_of(100), ROW);
        f.on_grow(110);
        assert!(f.button_visible());
        bottom(&mut f, 110);
        assert!(f.pinned());
        assert_eq!(f.new_lines(), 0);
        assert!(!f.button_visible());
        assert!(
            f.take_resume(),
            "snap onto the exact bottom so egui sticks again"
        );
        assert!(!f.take_resume(), "one frame only");
    }

    #[test]
    fn resume_is_a_one_shot() {
        let mut f = FollowState::new(100);
        f.on_scroll(0.0, max_of(100), ROW);
        f.on_grow(120);
        f.request_resume();
        assert_eq!(f.new_lines(), 0);
        assert!(f.pinned());
        assert!(f.take_resume());
        assert!(!f.take_resume(), "one frame only");
        assert_eq!(f.on_grow(125), 5);
        assert!(!f.button_visible(), "following again, nothing pending");
    }

    #[test]
    fn a_jump_away_from_the_tail_pauses_following() {
        let mut f = FollowState::new(100);
        bottom(&mut f, 100);
        assert!(f.pinned());

        f.on_jump();
        assert!(!f.pinned(), "a map jump stops sticking to the bottom");
        assert!(!f.button_visible(), "nothing is pending yet");
        assert!(!f.take_resume(), "and it does not snap back to the end");

        // Growth after the jump is unseen, exactly as if the user had scrolled.
        assert_eq!(f.on_grow(104), 4);
        assert_eq!(f.new_lines(), 4);
        assert!(f.button_visible());

        // A second jump while paused keeps the pending count.
        f.on_jump();
        assert_eq!(f.new_lines(), 4);
        assert!(!f.take_resume());

        // Scrolling back to the bottom resumes following.
        bottom(&mut f, 104);
        assert!(f.pinned());
        assert!(
            f.take_resume(),
            "snap onto the exact bottom so egui sticks again"
        );
        assert_eq!(f.new_lines(), 0);
    }

    #[test]
    fn truncate_clears_counts_and_follows_the_new_file() {
        let mut f = FollowState::new(100);
        f.on_scroll(0.0, max_of(100), ROW);
        f.on_grow(140);
        assert_eq!(f.new_lines(), 40);

        f.on_truncate();
        assert!(f.take_truncation());
        assert!(!f.take_truncation(), "notice is one-shot");
        assert!(f.pinned(), "truncation resumes following");
        assert_eq!(f.new_lines(), 0);
        assert!(!f.button_visible());
        assert!(f.take_resume(), "jump to the new content");

        // The new file indexes from zero and then grows: follow it.
        assert_eq!(f.on_grow(3), 3);
        bottom(&mut f, 3);
        assert!(f.pinned());
        assert_eq!(f.new_lines(), 0);
        assert!(!f.take_truncation());
    }

    #[test]
    fn shrinking_total_is_treated_as_truncation() {
        let mut f = FollowState::new(100);
        f.on_scroll(0.0, max_of(100), ROW);
        assert_eq!(f.on_grow(10), 0);
        assert!(f.take_truncation());
        assert!(f.pinned());
        assert_eq!(f.new_lines(), 0);
    }

    #[test]
    fn filter_rescan_does_not_pause_or_count() {
        let mut f = FollowState::new(100);
        bottom(&mut f, 100);
        // Filtering collapses the rows to nothing; egui reports no scrolling.
        f.on_scroll(0.0, 0.0, ROW);
        assert!(f.pinned());
        assert_eq!(f.on_grow(100), 0, "no new file lines, only fewer rows");
        assert_eq!(f.new_lines(), 0);
        assert!(!f.button_visible());
    }

    #[test]
    fn count_uses_total_lines_not_the_filtered_subset() {
        let mut f = FollowState::new(1000);
        bottom(&mut f, 1000);
        f.on_scroll(500.0, max_of(1000), ROW);
        // Only 2 of 20 appended lines match the filter; the count is still by
        // total growth, so the button promises 20 lines.
        assert_eq!(f.on_grow(1020), 20);
        assert_eq!(f.new_lines(), 20);
    }
}
