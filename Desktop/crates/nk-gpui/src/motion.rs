//! Short one-time animations. Each ends on its own and nothing here repeats, so an idle window
//! draws nothing extra. The "Animations" setting turns them all off.
use gpui::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const PAGE: Duration = Duration::from_millis(180);
const POP: Duration = Duration::from_millis(140);
const SIDEBAR: Duration = Duration::from_millis(180);
const GLOW: Duration = Duration::from_millis(120);

static ON: AtomicBool = AtomicBool::new(true);
/// Whether a mouse button is down, from the window's own events.
static HELD: AtomicBool = AtomicBool::new(false);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// 0 to 1, fast at first. `t` is the share of the time that has passed.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Runs `step` from 0 to 1 when `id` first shows up. The wrapper stays when animations are off,
/// so the ids (and with them the scroll positions) below it don't change with the setting.
fn enter(id: impl Into<ElementId>, time: Duration, el: Div, step: impl Fn(Div, f32) -> Div + 'static) -> AnyElement {
    let on = on();
    let time = if on { time } else { Duration::from_millis(1) };
    el.with_animation(id, Animation::new(time).with_easing(ease), move |el, t| if on { step(el, t) } else { el })
        .into_any_element()
}

/// A page: fades in while rising a little. A new `id` plays it again.
pub fn page(id: SharedString, el: Div) -> AnyElement {
    enter(id, PAGE, el.relative(), |el, t| el.opacity(t).top(px(8.0 * (1.0 - t))))
}

/// A dialog with a dimmed background: fades in.
pub fn dialog(id: &'static str, child: AnyElement) -> AnyElement {
    enter(id, POP, div().absolute().inset_0().child(child), |el, t| el.opacity(t))
}

/// A menu, toast or banner over the page: fades in while rising a little.
pub fn pop(id: impl Into<ElementId>, child: AnyElement) -> AnyElement {
    enter(id, POP, div().absolute().inset_0().child(child), |el, t| {
        let y = px(8.0 * (1.0 - t));
        el.opacity(t).top(y).bottom(-y)
    })
}

/// A panel docked on the right: fades in while sliding from the edge.
pub fn drawer(id: &'static str, child: AnyElement) -> AnyElement {
    enter(id, PAGE, div().relative().h_full().flex_shrink_0().child(child), |el, t| el.opacity(t).left(px(32.0 * (1.0 - t))))
}

pub fn set_held(held: bool) {
    HELD.store(held, Ordering::Relaxed);
}

/// Held down: buttons and cards dim a little. GPUI misses the release of a click shorter than a
/// frame and would leave the button dimmed, so this also asks whether a button is really down.
pub fn pressed(s: StyleRefinement) -> StyleRefinement {
    if on() && HELD.load(Ordering::Relaxed) { s.opacity(0.7) } else { s }
}

/// The sidebar's width while it opens or collapses; `None` when it isn't moving.
pub fn sidebar_width(moved: Option<Instant>, from: f32, to: f32) -> Option<f32> {
    width_at(moved.filter(|_| on())?.elapsed(), from, to)
}

fn width_at(passed: Duration, from: f32, to: f32) -> Option<f32> {
    (passed < SIDEBAR).then(|| from + (to - from) * ease(passed.as_secs_f32() / SIDEBAR.as_secs_f32()))
}

/// A hover background that fades in and out. Goes in as a card's first child; the card must be
/// `relative()`.
pub fn glow(id: impl Into<ElementId>, color: Hsla, radius: f32) -> impl IntoElement {
    div().absolute().inset_0().child(Glow { id: id.into(), color, radius: px(radius) })
}

struct Glow {
    id: ElementId,
    color: Hsla,
    radius: Pixels,
}

/// How strongly the glow shows (0 to 1), and when that was worked out.
#[derive(Clone, Copy)]
struct GlowState {
    level: f32,
    at: Instant,
    hovered: bool,
}

impl GlowState {
    /// The state after `passed`, heading for `hovered`.
    fn after(self, passed: Duration, hovered: bool) -> f32 {
        // Time before the pointer came or went doesn't count.
        let step = if hovered == self.hovered { passed.as_secs_f32() / GLOW.as_secs_f32() } else { 0.0 };
        if hovered { (self.level + step).min(1.0) } else { (self.level - step).max(0.0) }
    }
}

impl IntoElement for Glow {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Glow {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Hitbox {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        _: &mut App,
    ) {
        let Some(id) = id else { return };
        let hovered = hitbox.is_hovered(window);
        let level = window.with_element_state(id, |old: Option<GlowState>, _| {
            let now = Instant::now();
            let level = match old {
                Some(old) if on() => old.after(now - old.at, hovered),
                _ => f32::from(u8::from(hovered)),
            };
            (level, GlowState { level, at: now, hovered })
        });
        if level > 0.0 {
            window.paint_quad(fill(bounds, self.color.opacity(level)).corner_radii(self.radius));
        }
        if level != f32::from(u8::from(hovered)) {
            window.request_animation_frame();
        }
        let (view, hitbox) = (window.current_view(), hitbox.clone());
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) != hovered {
                cx.notify(view);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{ease, pressed, set_held, sidebar_width, width_at, GlowState};
    use std::time::{Duration, Instant};

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn easing_starts_fast_and_stays_in_range() {
        assert_eq!((ease(0.0), ease(1.0), ease(5.0)), (0.0, 1.0, 1.0));
        assert!(ease(0.5) > 0.8);
    }

    #[test]
    fn the_sidebar_moves_once_and_then_rests() {
        assert_eq!(width_at(MS(0), 240.0, 72.0), Some(240.0));
        let mid = width_at(MS(90), 240.0, 72.0).unwrap();
        assert!(mid > 72.0 && mid < 156.0, "{mid}");
        assert_eq!(width_at(MS(180), 240.0, 72.0), None);
        assert_eq!(sidebar_width(None, 240.0, 72.0), None);
    }

    #[test]
    fn nothing_stays_dimmed_once_the_button_is_up() {
        set_held(true);
        assert_eq!(pressed(Default::default()).opacity, Some(0.7));
        set_held(false);
        assert_eq!(pressed(Default::default()).opacity, None);
    }

    #[test]
    fn the_glow_fades_both_ways_and_turns_around_midway() {
        let s = |level, hovered| GlowState { level, hovered, at: Instant::now() };
        assert_eq!(s(0.0, false).after(MS(5000), true), 0.0, "an old card doesn't jump to full");
        assert!((s(0.0, true).after(MS(60), true) - 0.5).abs() < 0.01);
        assert_eq!(s(0.5, true).after(MS(500), true), 1.0);
        assert_eq!(s(0.5, true).after(MS(60), false), 0.5);
        assert!(s(0.5, false).after(MS(60), false) < 0.01);
    }
}
