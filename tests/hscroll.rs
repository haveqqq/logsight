//! Horizontal scrolling wiring (feature C).
//!
//! The log view is one vertical `ScrollArea` with horizontal scrolling enabled
//! and its content width taken from the longest line, so egui draws the bottom
//! scroll bar and maps shift+wheel onto the x axis. That mapping lives inside
//! egui, so this drives a headless context with the same scroll-area setup the
//! view uses and checks which axis actually moves.

use egui::{
    pos2, vec2, Event, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, RawInput, Rect,
    TouchPhase, Vec2,
};

const CONTENT_W: f32 = 4000.0;
const ROW_H: f32 = 20.0;
const ROWS: usize = 200;

#[derive(Debug, Clone, Copy)]
struct Offsets {
    x: f32,
    y: f32,
    content: Vec2,
}

/// One frame of the log view's scroll area: fixed row height, content width
/// from the estimated longest line, both axes scrollable.
fn frame(ctx: &egui::Context, events: Vec<Event>, time: f64) -> Offsets {
    let mut out = Offsets {
        x: 0.0,
        y: 0.0,
        content: Vec2::ZERO,
    };
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
        time: Some(time),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_pass(input, |ctx| {
        ctx.root_ui(|ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let areas = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .hscroll(true)
                    .show_rows(ui, ROW_H, ROWS, |ui, range| {
                        ui.set_min_width(CONTENT_W);
                        for _ in range {
                            ui.allocate_exact_size(
                                vec2(ui.available_width(), ROW_H),
                                egui::Sense::hover(),
                            );
                        }
                    });
                out.x = areas.state.clamped_offset().x;
                out.y = areas.state.clamped_offset().y;
                out.content = areas.content_size;
            });
        });
    });
    output.textures_delta.clear();
    out
}

fn hover() -> Event {
    Event::PointerMoved(pos2(300.0, 300.0))
}

fn wheel(dy: f32, shift: bool) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers {
            shift,
            ..Default::default()
        },
    }
}

/// A context with the pointer parked over the scroll area.
fn settled() -> (egui::Context, Offsets) {
    let ctx = egui::Context::default();
    for i in 0..5 {
        frame(&ctx, vec![hover()], i as f64 * 0.016);
    }
    let now = frame(&ctx, vec![], 0.1);
    (ctx, now)
}

#[test]
fn content_is_wider_than_the_viewport() {
    let (_ctx, o) = settled();
    assert!(
        o.content.x >= CONTENT_W,
        "min width must reach the content size, got {:?}",
        o.content
    );
    assert!(o.content.y > 600.0, "rows must overflow vertically too");
    assert_eq!(
        (o.x, o.y),
        (0.0, 0.0),
        "a fresh view starts at the top left"
    );
}

#[test]
fn shift_wheel_scrolls_sideways_only() {
    let (ctx, o0) = settled();
    let o = frame(&ctx, vec![hover(), wheel(-40.0, true)], 0.12);
    assert!(
        o.x > o0.x,
        "shift+wheel must move the horizontal offset ({} -> {})",
        o0.x,
        o.x
    );
    assert_eq!(o.y, o0.y, "and must not scroll vertically");
}

#[test]
fn plain_wheel_scrolls_vertically_only() {
    let (ctx, o0) = settled();
    let o = frame(&ctx, vec![hover(), wheel(-40.0, false)], 0.12);
    assert!(o.y > o0.y, "plain wheel scrolls down ({} -> {})", o0.y, o.y);
    assert_eq!(o.x, o0.x, "and must not scroll sideways");
}
