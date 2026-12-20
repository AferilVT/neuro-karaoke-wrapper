//! The window's own frame on Linux: rounded corners, a thin outline and edges to resize from.
//! Windows and macOS do all of this themselves, and there the corners stay 0 here.
use crate::theme::Colors;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, CursorStyle, Decorations, InteractiveElement, IntoElement, MouseButton, ParentElement,
    ResizeEdge, Styled, Window, WindowDecorations,
};

const RADIUS: f32 = 12.0;
/// How far inside the window its edges can be grabbed. Less than the title bar buttons' padding
/// plus their rounding, and less than the gap around the panels.
const GRAB: f32 = 5.0;
const CORNER_GRAB: f32 = 12.0;

/// What to ask the system for: on Linux we draw the frame, as the title bar is ours anyway.
pub fn wanted() -> Option<WindowDecorations> {
    cfg!(target_os = "linux").then_some(WindowDecorations::Client)
}

/// How round each corner of the window is. GPUI clips to rectangles only, so everything that
/// paints into a corner of the window has to be rounded by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Corners {
    tl: f32,
    tr: f32,
    bl: f32,
    br: f32,
}

impl Corners {
    pub fn of(window: &Window) -> Self {
        Self::new(window.window_decorations(), window.is_maximized() || window.is_fullscreen())
    }

    fn new(decorations: Decorations, fills_screen: bool) -> Self {
        let Decorations::Client { tiling } = decorations else { return Self::default() };
        if fills_screen {
            return Self::default();
        }
        // A corner touching the screen's edge or a neighbour window stays square.
        let radius = |a: bool, b: bool| if a || b { 0.0 } else { RADIUS };
        Self {
            tl: radius(tiling.top, tiling.left),
            tr: radius(tiling.top, tiling.right),
            bl: radius(tiling.bottom, tiling.left),
            br: radius(tiling.bottom, tiling.right),
        }
    }

    pub fn round<E: Styled>(self, el: E) -> E {
        self.round_bottom(el.rounded_tl(px(self.tl)).rounded_tr(px(self.tr)))
    }

    /// For layers that start below the title bar.
    pub fn round_bottom<E: Styled>(self, el: E) -> E {
        el.rounded_bl(px(self.bl)).rounded_br(px(self.br))
    }
}

/// The outline and the resize edges, drawn over everything else. None where the system does it.
pub fn render_frame(window: &Window, corners: Corners, c: Colors) -> Option<AnyElement> {
    let Decorations::Client { tiling } = window.window_decorations() else { return None };
    if window.is_maximized() || window.is_fullscreen() {
        return None;
    }
    let edge = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
        div().id(id).absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
    };
    let (g, k) = (px(GRAB), px(CORNER_GRAB));
    use CursorStyle::{ResizeLeftRight, ResizeUpDown, ResizeUpLeftDownRight, ResizeUpRightDownLeft};
    Some(
        div()
            .absolute()
            .inset_0()
            // No id and no listeners: clicks go through to the app.
            .child(corners.round(div().absolute().inset_0().border_1().border_color(c.text_primary.opacity(0.12))))
            .when(!tiling.top, |el| el.child(edge("rs-t", ResizeEdge::Top, ResizeUpDown).top_0().left_0().right_0().h(g)))
            .when(!tiling.bottom, |el| {
                el.child(edge("rs-b", ResizeEdge::Bottom, ResizeUpDown).bottom_0().left_0().right_0().h(g))
            })
            .when(!tiling.left, |el| el.child(edge("rs-l", ResizeEdge::Left, ResizeLeftRight).left_0().top_0().bottom_0().w(g)))
            .when(!tiling.right, |el| {
                el.child(edge("rs-r", ResizeEdge::Right, ResizeLeftRight).right_0().top_0().bottom_0().w(g))
            })
            // After the sides, so the corners win where they overlap.
            .when(!tiling.top && !tiling.left, |el| {
                el.child(edge("rs-tl", ResizeEdge::TopLeft, ResizeUpLeftDownRight).top_0().left_0().size(g))
            })
            .when(!tiling.top && !tiling.right, |el| {
                // Small: the close button is right next to it.
                el.child(edge("rs-tr", ResizeEdge::TopRight, ResizeUpRightDownLeft).top_0().right_0().size(g))
            })
            .when(!tiling.bottom && !tiling.left, |el| {
                el.child(edge("rs-bl", ResizeEdge::BottomLeft, ResizeUpRightDownLeft).bottom_0().left_0().size(k))
            })
            .when(!tiling.bottom && !tiling.right, |el| {
                el.child(edge("rs-br", ResizeEdge::BottomRight, ResizeUpLeftDownRight).bottom_0().right_0().size(k))
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::{Corners, RADIUS};
    use gpui::{Decorations, Tiling};

    fn all(r: f32) -> Corners {
        Corners { tl: r, tr: r, bl: r, br: r }
    }

    #[test]
    fn a_free_window_is_rounded_and_a_full_one_is_not() {
        let free = Decorations::Client { tiling: Tiling::default() };
        assert_eq!(Corners::new(free, false), all(RADIUS));
        assert_eq!(Corners::new(free, true), all(0.0));
        assert_eq!(Corners::new(Decorations::Client { tiling: Tiling::tiled() }, false), all(0.0));
    }

    #[test]
    fn the_systems_own_frame_is_left_alone() {
        assert_eq!(Corners::new(Decorations::Server, false), all(0.0));
    }

    #[test]
    fn a_window_snapped_to_the_left_half_is_rounded_on_the_right_if_free_there() {
        let tiling = Tiling { left: true, ..Default::default() };
        let c = Corners::new(Decorations::Client { tiling }, false);
        assert_eq!(c, Corners { tl: 0.0, tr: RADIUS, bl: 0.0, br: RADIUS });
    }
}
