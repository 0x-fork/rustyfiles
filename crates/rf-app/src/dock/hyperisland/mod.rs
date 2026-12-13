//! HyperIsland: the middle island grows upwards for a moment when something happens on the PC (the volume, the brightness, a headset,
//! the charger, the keyboard language, a drive that may be pulled out), like the iPhone's Dynamic Island. Design:
//! notes/design/2026-12-13-hyperisland.md; the rules (what shows, how long, which form, what size) are `rf_win::dock::hyperisland`.
//!
//! HOW IT IS SHOWN. In the Dock the middle island GROWS (the "panels grow out of the islands" machinery, `grow_host`, with
//! `Owner::Hyper`): its row, the app icons, stays as the bottom row of the grown glass and keeps working (the island's window is put
//! back above the grown one), and HyperIsland's content stands above the icons. A change of what it shows (another alert, the
//! expanded form) moves the glass on the spring (`grow_host`'s resize), never by a jump. The window is a pop-up that is never
//! activated in its compact form (the program in front keeps the keyboard); a click opens the expanded form, which takes the keyboard
//! so that Escape can put it back.
//!
//! WHAT RUNS. Nothing while nothing is shown: one timer is set to the model's next deadline while something is, and the window is
//! hidden (not destroyed) when the last activity is over. Turning the switch off closes the window and lets go of everything.

pub(crate) mod sources;
mod view;

use std::time::Duration;

use gpui_kit::*;
use rf_win::dock::hyperisland::{self as rules, Activity, Form, Island};
use rf_win::dock::layout::Rect;
use rf_win::dock::panel::{self as geo, Side};

use super::backdrop;
use super::grow_host::{self, HyperHooks, Owner, Prep, Slot};
use super::host::{self, Kind};

pub use view::HyperView;

/// What can happen to HyperIsland.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Something happened: it takes the compact place.
    Push(Activity),
    /// The double click: the next activity comes round.
    Cycle,
    /// The click: the compact activity opens.
    Expand,
    /// Escape or a click elsewhere: the expanded form is put back.
    Collapse,
}

struct Hyper {
    window: WindowHandle<HyperView>,
    hwnd: isize,
    model: Island,
    /// The window is on the screen (or on its way out).
    shown: bool,
    /// The closing motion is running: the window is hidden when it ends.
    closing: bool,
    timer: Option<Task<()>>,
    hide: Option<Task<()>>,
    /// The alerts' sources (dropped with HyperIsland: nothing is watched while it is off).
    _sources: Option<sources::Sources>,
    /// Shown in its full-screen form: alone at the bottom of a monitor whose Dock is hidden for a full-screen program.
    full_screen: bool,
    /// The monitor whose middle island grows for it now (a growth stays with its island: another monitor is a new growth).
    mon: Option<host::MonId>,
}

impl Global for Hyper {}

fn hyper_mut(cx: &mut App) -> Option<&mut Hyper> {
    if cx.has_global::<Hyper>() { Some(cx.global_mut::<Hyper>()) } else { None }
}

/// The settings were read (at the Dock's start, and whenever the file is read again): HyperIsland starts or stops with its switch.
pub(crate) fn on_settings(cx: &mut App) {
    let want = cx.try_global::<crate::settings::Settings>().is_some_and(|s| s.dock_hyperisland);
    match (want, cx.has_global::<Hyper>()) {
        (true, false) => start(cx),
        (false, true) => stop(cx),
        _ => {}
    }
}

/// Starts HyperIsland (its switch is on and it is not running).
fn start(cx: &mut App) {
    if cx.has_global::<Hyper>() {
        return;
    }
    let Some((scale, _)) = host::monitor_work(cx) else { return };
    let near = host::visible_glass_rect(Kind::Middle, cx).unwrap_or(Rect::new(0, 0, 1, 1));
    let initial = (rules::EXPANDED_W, rules::COMPACT_H + 120.0);
    let Some(window) = super::popup_win::open_hidden(initial, None, near, scale, |cx| apply(Event::Collapse, cx), |window, cx| HyperView::new(window, cx), cx) else {
        return;
    };
    let hwnd = window.read_with(cx, |v, _| v.hwnd()).unwrap_or(0);
    grow_host::set_hyper_hooks(Some(HyperHooks { redraw, place_again: refresh }), cx);
    cx.set_global(Hyper { window, hwnd, model: Island::new(), shown: false, closing: false, timer: None, hide: None, _sources: None, full_screen: false, mon: None });
    let started = sources::start(cx);
    if let Some(h) = hyper_mut(cx) {
        h._sources = Some(started);
    }
    log::info!("hyperisland: started");
}

/// Stops HyperIsland (the switch turned off, the Dock closing): the growth ends at once, the window goes.
fn stop(cx: &mut App) {
    if !cx.has_global::<Hyper>() {
        return;
    }
    grow_host::abort_of(Slot::Hyper, cx);
    grow_host::set_hyper_hooks(None, cx);
    let h = cx.remove_global::<Hyper>();
    let _ = h.window.update(cx, |_, window, _| window.remove_window());
    log::info!("hyperisland: stopped");
}

/// Previous, play / pause or next (the expanded music form).
pub(crate) fn transport(t: rf_win::sysstatus::media::Transport, cx: &App) {
    if let Some(s) = cx.try_global::<Hyper>().and_then(|h| h._sources.as_ref()) {
        s.transport(t);
    }
}

/// Whether a double click on the middle island's empty glass goes to HyperIsland: it has something, shown or closed by the user.
pub(crate) fn takes_double_click(cx: &App) -> bool {
    cx.try_global::<Hyper>().is_some_and(|h| h.model.has_live())
}

/// Whether it shows in its full-screen form (no island grows then: the view fills its window).
pub(crate) fn full_screen(cx: &App) -> bool {
    cx.try_global::<Hyper>().is_some_and(|h| h.full_screen)
}

/// The activities and the form now, for the view.
pub(crate) fn model(cx: &App) -> Option<&Island> {
    cx.try_global::<Hyper>().map(|h| &h.model)
}

/// Something happened (from the sources, the islands, the view).
pub fn apply(event: Event, cx: &mut App) {
    let now = backdrop::now_ms();
    let Some(h) = hyper_mut(cx) else { return };
    match event {
        Event::Push(a) => h.model.push(a, now),
        Event::Cycle => h.model.cycle(now),
        Event::Expand => h.model.expand(),
        Event::Collapse => h.model.collapse(now),
    }
    refresh(cx);
}

/// Shows what the model says: grows, changes size, or shrinks back into the island. Also the growth's "place again" hook.
fn refresh(cx: &mut App) {
    let now = backdrop::now_ms();
    let Some(h) = hyper_mut(cx) else { return };
    h.model.tick(now);
    let form = h.model.form();
    let kind = h.model.compact().map(Activity::kind);
    let (hwnd, shown, closing) = (h.hwnd, h.shown, h.closing);
    if form == Form::Hidden {
        if shown && !closing {
            close(cx);
        }
        return;
    }
    // the monitor the user is looking at: the one of the window in front (unless a panel is open on another monitor's dock)
    let docks: Vec<(host::MonId, Rect)> = host::dock_monitors(cx).into_iter().map(|(m, info)| (m, info.rect)).collect();
    let rects: Vec<Rect> = docks.iter().map(|(_, r)| *r).collect();
    let primary = docks.iter().find(|(m, _)| m.is_home()).or(docks.first()).map(|(_, r)| *r).unwrap_or(Rect::new(0, 0, 1, 1));
    let target = rules::target_monitor(rf_win::dock::fullscreen::foreground().map(|f| f.rect), &rects, primary);
    if let Some((mon, _)) = docks.iter().find(|(_, r)| *r == target) {
        host::claim_active(*mon, cx);
    }
    let mon = host::active(cx);
    if host::is_fullscreen_on(mon, cx) {
        // the Dock there is hidden for a full-screen program: alone at the monitor's bottom, never over exclusive full screen (a game
        // drawing straight to the screen would break or drop out of it)
        if rf_win::dock::fullscreen::exclusive_d3d() {
            // (the times still run: what is over goes, as if it had been shown)
            schedule(cx);
            return;
        }
        let Some((scale, _)) = host::monitor_work(cx) else { return };
        let monitor = docks.iter().find(|(m, _)| *m == mon).map_or(target, |(_, r)| *r);
        show_full_screen(hwnd, rules::rect_for(form, kind, monitor, scale, true), cx);
        schedule(cx);
        return;
    }
    let Some(cfg) = grow_host::config_hyper(cx) else { return };
    let (Some(glass), Some((scale, _)), Some(island)) = (host::visible_glass_rect(Kind::Middle, cx), host::monitor_work(cx), host::island_glass(Kind::Middle, cx)) else {
        return;
    };
    let dark = island.borrow().dark();
    // the user moved to another monitor while the island was up: the growth of the old island ends at once and the new one grows
    let moved = cx.try_global::<Hyper>().is_some_and(|h| h.shown && !h.full_screen && h.mon.is_some_and(|m| m != mon));
    if moved {
        grow_host::abort_of(Slot::Hyper, cx);
        hide_full_screen(cx);
    }
    let shown = shown && !moved;
    let content = rules::rect_for(form, kind, glass, scale, false);
    let Some(grown) = grow_host::prepare(Prep { owner: Owner::Hyper, cfg, side: Side::Left, island_glass: glass, panel: content, hwnd, island, dark, scale }, cx) else {
        return;
    };
    let was_full_screen = cx.try_global::<Hyper>().is_some_and(|h| h.full_screen);
    if let Some(h) = hyper_mut(cx) {
        h.closing = false;
        h.hide = None;
        h.full_screen = false;
        h.mon = Some(mon);
    }
    if was_full_screen {
        // (the full-screen program went while HyperIsland stood alone: it is shown again as the island's growth)
        hide_full_screen(cx);
        show(hwnd, grown, dark, cx);
    } else if !shown {
        show(hwnd, grown, dark, cx);
    } else {
        cx.spawn(async move |cx| {
            geo::show_at(hwnd, grown);
            if let Some(after) = cx.update(|cx| grow_host::after_move_of(Slot::Hyper, cx)) {
                after();
            }
            // (placing the window puts it on top of the topmost windows again: the middle island goes back above it, or its icons
            // disappeared under the grown glass)
            if let Some(island) = cx.update(|cx| grow_host::island_to_raise_of(Slot::Hyper, cx)) {
                rf_win::dock::island::raise(island);
            }
        })
        .detach();
        redraw(cx);
    }
    schedule(cx);
}

/// First showing: the window's region is the island's before it appears, then it is placed (topmost, not activated), the island goes
/// back above it, the glass is attached and the growth's clock starts when the glass runs.
fn show(hwnd: isize, grown: Rect, dark: bool, cx: &mut App) {
    if let Some(h) = hyper_mut(cx) {
        h.shown = true;
    }
    let window = cx.global::<Hyper>().window;
    cx.spawn(async move |cx| {
        rf_win::window::set_dark_mode(hwnd, dark);
        if let Some(prepare_window) = cx.update(|cx| grow_host::before_show_of(Slot::Hyper, cx)) {
            prepare_window();
        }
        geo::show_at(hwnd, grown);
        if let Some(island) = cx.update(|cx| grow_host::island_to_raise_of(Slot::Hyper, cx)) {
            rf_win::dock::island::raise(island);
        }
        cx.update(|cx| {
            let _ = window.update(cx, |v, window, cx| v.on_shown(dark, window, cx));
            grow_host::shown_of(Slot::Hyper, cx);
        });
    })
    .detach();
}

/// The full-screen form: the window stands at `rect`, topmost and not activated, with a glass of its own (no island grows: the Dock is
/// hidden). It appears in one step; the island's spring is for the Dock.
fn show_full_screen(hwnd: isize, rect: Rect, cx: &mut App) {
    grow_host::abort_of(Slot::Hyper, cx);
    let Some(h) = hyper_mut(cx) else { return };
    let first = !h.full_screen || !h.shown;
    h.full_screen = true;
    h.shown = true;
    h.closing = false;
    let window = h.window;
    cx.spawn(async move |cx| {
        geo::show_at(hwnd, rect);
        if first {
            cx.update(|cx| {
                let _ = window.update(cx, |v, window, cx| {
                    v.on_hidden(window, cx);
                    let dark = host::island_glass(Kind::Middle, cx).is_some_and(|i| i.borrow().dark());
                    v.on_shown(dark, window, cx);
                });
            });
        }
    })
    .detach();
    redraw(cx);
}

fn hide_full_screen(cx: &mut App) {
    let Some(h) = cx.try_global::<Hyper>() else { return };
    let (hwnd, window) = (h.hwnd, h.window);
    cx.spawn(async move |_| geo::hide(hwnd)).detach();
    let _ = window.update(cx, |v, window, cx| v.on_hidden(window, cx));
    if let Some(h) = hyper_mut(cx) {
        h.shown = false;
    }
}

/// The last activity is over: the glass goes back into the island, then the window is hidden.
fn close(cx: &mut App) {
    if cx.try_global::<Hyper>().is_some_and(|h| h.full_screen) {
        hide_full_screen(cx);
        if let Some(h) = hyper_mut(cx) {
            h.full_screen = false;
            h.timer = None;
        }
        return;
    }
    let Some(ms) = grow_host::begin_close_of(Slot::Hyper, cx) else {
        // (no growth to shrink: the glass never came, or it was let go already; the window goes at once)
        if let Some(h) = hyper_mut(cx) {
            h.closing = true;
        }
        hide_now(cx);
        return;
    };
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(u64::from(ms))).await;
        cx.update(hide_now);
    });
    if let Some(h) = hyper_mut(cx) {
        h.closing = true;
        h.hide = Some(task);
        h.timer = None;
    }
}

fn hide_now(cx: &mut App) {
    let Some(h) = hyper_mut(cx) else { return };
    // (something came while it was shrinking: `refresh` turned it round and dropped this task; a late run changes nothing)
    if !h.closing {
        return;
    }
    h.shown = false;
    h.closing = false;
    h.hide = None;
    h.mon = None;
    let (hwnd, window) = (h.hwnd, h.window);
    // (a window call from the message loop, never inside an update of the app: hiding moves the window, and GPUI's own handling of
    // that move borrows the app; made here it found the app borrowed, seen in a try dock's log)
    cx.spawn(async move |_| geo::hide(hwnd)).detach();
    grow_host::finish_of(Owner::Hyper, cx);
    let _ = window.update(cx, |v, window, cx| v.on_hidden(window, cx));
}

/// One timer, to the model's next deadline (none while nothing will change by itself).
fn schedule(cx: &mut App) {
    let Some(h) = cx.try_global::<Hyper>() else { return };
    let Some(at) = h.model.next_deadline() else {
        if let Some(h) = hyper_mut(cx) {
            h.timer = None;
        }
        return;
    };
    let wait = at.saturating_sub(backdrop::now_ms()) + 5;
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(wait)).await;
        cx.update(refresh);
    });
    if let Some(h) = hyper_mut(cx) {
        h.timer = Some(task);
    }
}

/// The view draws again (the growth's hook, and every change of the model).
fn redraw(cx: &mut App) {
    if let Some(window) = cx.try_global::<Hyper>().map(|h| h.window) {
        let _ = window.update(cx, |_, _, cx| cx.notify());
    }
}

// ---------------------------------------------------------------- the full-screen form's own motion

/// The full-screen form's rectangle on the spring (the Dock is hidden then, so no island grows: HyperIsland stands alone at the bottom
/// of the monitor and moves itself). The spring is the one a grown panel's change of size moves on (`grow::RESIZE_MS`,
/// `grow::RESIZE_BOUNCE`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    from: Rect,
    to: Rect,
    start_ms: u64,
    instant: bool,
}

impl Motion {
    pub fn new(from: Rect, to: Rect, start_ms: u64) -> Motion {
        Motion { from, to, start_ms, instant: false }
    }

    /// With "Animations" off: one step.
    pub fn instant(from: Rect, to: Rect) -> Motion {
        Motion { from, to, start_ms: 0, instant: true }
    }

    /// How long the motion takes before it lands exactly (the spring is well within a pixel by then).
    pub fn duration_ms(&self) -> u64 {
        if self.instant { 0 } else { (rf_win::dock::grow::RESIZE_MS * 1.5) as u64 }
    }

    pub fn at(&self, now_ms: u64) -> Rect {
        let t = now_ms.saturating_sub(self.start_ms);
        if self.instant || t >= self.duration_ms() {
            return self.to;
        }
        let spring = rf_win::dock::spring::Spring::new(rf_win::dock::grow::RESIZE_MS, rf_win::dock::grow::RESIZE_BOUNCE);
        let (left, _) = spring.at(1.0, 0.0, t as f32);
        let s = 1.0 - left;
        let mix = |a: i32, b: i32| (a as f32 + (b - a) as f32 * s).round() as i32;
        Rect::new(mix(self.from.left, self.to.left), mix(self.from.top, self.to.top), mix(self.from.right, self.to.right), mix(self.from.bottom, self.to.bottom))
    }
}

#[cfg(test)]
mod tests {
    use super::Motion;
    use rf_win::dock::layout::Rect;

    #[test]
    fn the_full_screen_form_moves_on_the_spring_and_lands_exactly() {
        let (from, to) = (Rect::new(1170, 1410, 1390, 1410), Rect::new(1170, 1374, 1390, 1410));
        let m = Motion::new(from, to, 0);
        assert_eq!(m.at(0), from);
        assert_eq!(m.at(m.duration_ms() + 1000), to);
        let mid = m.at(m.duration_ms() / 2);
        assert!(mid.top < from.top && mid.top >= to.top - 12, "on its way, a little past at most: {mid:?}");
    }

    #[test]
    fn with_animations_off_the_motion_is_one_step() {
        let m = Motion::instant(Rect::new(0, 0, 0, 0), Rect::new(0, 0, 220, 36));
        assert_eq!(m.at(0), Rect::new(0, 0, 220, 36));
    }
}
