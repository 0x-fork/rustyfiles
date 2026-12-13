//! HyperIsland's window content: the compact row of the activity in front (a symbol, its words, a level bar for the volume and the
//! brightness), the small circle of the one before it, and the expanded form the user's click opens. It draws inside the content
//! rectangle of the grown glass (`grow_host::view_frame_of`), above the middle island's own row.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::hyperisland::{Activity, Form};

use super::super::grow_host::{self, Owner};
use super::super::panel_parts::Look;
use super::Event;
use crate::glass_watch::{self, PopupGlass};
use crate::t;

pub struct HyperView {
    hwnd: isize,
    popup: Option<PopupGlass>,
    _watch: Option<Task<()>>,
    shown: bool,
    focus: FocusHandle,
    /// A first click waits out the double-click time before it opens the expanded form: a double click only cycles.
    pending_expand: Option<Task<()>>,
    _activation: Option<Subscription>,
}

impl HyperView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // a click elsewhere (another program takes the foreground) puts the expanded form back
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() && super::model(cx).is_some_and(|m| m.form() == Form::Expanded) {
                cx.defer(|cx| super::apply(Event::Collapse, cx));
            }
        });
        HyperView {
            hwnd: crate::look::window::hwnd_of(window),
            popup: None,
            _watch: None,
            shown: false,
            focus: cx.focus_handle(),
            pending_expand: None,
            _activation: Some(activation),
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// The window is on the screen: its glass is a shape the growth moves (as a grown panel's).
    pub fn on_shown(&mut self, dark: bool, _window: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        if self.popup.is_none() {
            self.popup = Some(match grow_host::shape_for_attach_of(Owner::Hyper, cx) {
                Some((shape, radius)) => PopupGlass::start_dock_panel_shaped(self.hwnd, dark, shape, radius),
                None => PopupGlass::start_dock_panel(self.hwnd, dark),
            });
            self._watch = Some(glass_watch::watch(cx, |this: &mut Self| this.popup.as_mut()));
        }
        cx.notify();
    }

    pub fn on_hidden(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.shown = false;
        self.popup = None;
        self._watch = None;
        cx.notify();
    }
}

/// The symbol of an activity.
fn icon_of(a: &Activity) -> L {
    match a {
        Activity::Volume { muted: true, .. } => L::VolumeX,
        Activity::Volume { level, .. } if *level < 0.5 => L::Volume,
        Activity::Volume { .. } => L::Volume2,
        Activity::Brightness { .. } => L::Sun,
        Activity::Headset { .. } => L::Headphones,
        Activity::Power { plugged: true, .. } => L::BatteryCharging,
        Activity::Power { .. } => L::BatteryLow,
        Activity::Language { .. } => L::Keyboard,
        Activity::SafeToRemove { .. } => L::Usb,
        Activity::Music { .. } => L::Music,
    }
}

/// What the island says: its main words, the quieter second line (the artist, the drive...) and the level (0 to 1) when it has one.
fn words_of(a: &Activity) -> (String, Option<String>, Option<f32>) {
    let pct = |v: f32| format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as i32);
    match a {
        Activity::Volume { muted: true, .. } => (t!("Sessiz").to_string(), None, Some(0.0)),
        Activity::Volume { level, .. } => (pct(*level), None, Some(*level)),
        Activity::Brightness { level } => (pct(*level), None, Some(*level)),
        Activity::Headset { name, battery } => (name.clone(), battery.map(|b| format!("{b}%")), None),
        Activity::Power { plugged: true, percent, .. } => (t!("Şarj oluyor").to_string(), percent.map(|p| format!("{p}%")), None),
        Activity::Power { low: true, percent, .. } => (t!("Pil azaldı").to_string(), percent.map(|p| format!("{p}%")), None),
        Activity::Power { percent, .. } => (t!("Pilde").to_string(), percent.map(|p| format!("{p}%")), None),
        Activity::Language { code } => (code.clone(), None, None),
        Activity::SafeToRemove { letter, label } => (t!("Çıkarılabilir").to_string(), Some(format!("{label} ({letter}:)")), None),
        Activity::Music { title, artist, .. } => (title.clone(), (!artist.is_empty()).then(|| artist.clone()), None),
    }
}

/// The colours of the island, from the middle island's palette of the moment.
#[derive(Clone, Copy)]
struct Ink {
    text: Hsla,
    quiet: Hsla,
    accent: Hsla,
    /// The capsule: a deep, nearly black glass on a dark Dock, a faint shade on a light one.
    capsule: Hsla,
    track: Hsla,
}

impl Render for HyperView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let grown = grow_host::view_frame_of(Owner::Hyper, cx).filter(|_| self.shown);
        let alone = self.shown && grown.is_none() && super::full_screen(cx);
        if grown.is_none() && !alone {
            return div().size_full().into_any_element();
        }
        if grown.is_some_and(|g| g.moving) {
            window.request_animation_frame();
        }
        let Some(island) = super::super::host::island_glass(super::super::host::Kind::Middle, cx) else {
            return div().size_full().into_any_element();
        };
        let (pal, _) = super::super::host::frame_palette(&island, window);
        let look = Look::of(pal);
        let fill = glass_watch::dock_panel_fill(look.dark, grown.map_or_else(|| self.popup.as_ref().is_none_or(|g| g.fallback()), |g| g.plain));
        let ink = Ink {
            text: look.pal.text().hsla(),
            quiet: look.pal.text_secondary().hsla(),
            accent: look.accent,
            capsule: if look.dark { gpui_kit::black().opacity(0.55) } else { gpui_kit::black().opacity(0.08) },
            track: look.pal.text_secondary().hsla().opacity(0.25),
        };
        let (form, compact, minimal) = super::model(cx).map_or((Form::Hidden, None, None), |m| (m.form(), m.compact().cloned(), m.minimal().cloned()));
        let Some(a) = compact else {
            return div().size_full().into_any_element();
        };
        let body = if form == Form::Expanded { expanded(&a, ink, cx) } else { capsule(&a, minimal.as_ref(), ink) };
        div()
            .id("hyperisland")
            .relative()
            .size_full()
            .children(grown.map(|g| super::super::grow_view::wash(&g, fill)))
            .when(alone, |d| d.rounded_full().bg(fill))
            .text_size(px(13.))
            .text_color(ink.text)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.defer(|cx| super::apply(Event::Collapse, cx));
                }
            }))
            .child(
                match grown {
                    Some(g) => super::super::grow_view::body(&g, body),
                    None => div().absolute().size_full().child(body),
                }
                .id("hyperisland-body")
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if ev.click_count >= 2 {
                        // (the first click's opening is called off: a double click only brings the next activity round)
                        this.pending_expand = None;
                        cx.defer(|cx| super::apply(Event::Cycle, cx));
                        return;
                    }
                    let expanded = super::model(cx).is_some_and(|m| m.form() == Form::Expanded);
                    if expanded {
                        cx.defer(|cx| super::apply(Event::Collapse, cx));
                        return;
                    }
                    let wait = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
                    this.pending_expand = Some(cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(u64::from(wait))).await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            this.pending_expand = None;
                            // (the expanded form takes the keyboard, so that Escape puts it back)
                            rf_win::window::bring_to_front_quietly(this.hwnd);
                            window.focus(&this.focus, cx);
                            cx.defer(|cx| super::apply(Event::Expand, cx));
                        });
                    }));
                })),
            )
            .into_any_element()
    }
}

/// The level as a thin line: the part that is filled in the accent colour.
fn level_line(level: f32, width: f32, ink: Ink) -> Div {
    div().w(px(width)).h(px(3.)).rounded_full().bg(ink.track).child(div().h_full().rounded_full().bg(ink.accent).w(px(width * level.clamp(0.0, 1.0))))
}

/// The compact form: a capsule in the middle of the grown glass, the activity's symbol in a small round plate, its words and its
/// level, all centred; the activity before it as a small circle at the capsule's end.
fn capsule(a: &Activity, minimal: Option<&Activity>, ink: Ink) -> AnyElement {
    let (main, second, level) = words_of(a);
    let plate = div().size(px(22.)).flex_shrink_0().rounded_full().bg(ink.accent.opacity(0.18)).flex().items_center().justify_center().child(Icon::new(icon_of(a)).size(px(13.)).text_color(ink.accent));
    let words = h_flex()
        .min_w_0()
        .gap(px(6.))
        .items_baseline()
        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(main))
        .children(second.map(|s| div().truncate().text_size(px(11.)).text_color(ink.quiet).child(s)));
    let pill = h_flex()
        .h(px(30.))
        .max_w_full()
        .px(px(5.))
        .pr(px(14.))
        .gap(px(9.))
        .items_center()
        .rounded_full()
        .bg(ink.capsule)
        .child(plate)
        .child(words)
        .children(level.map(|l| level_line(l, 96.0, ink)))
        .children(minimal.map(|m| {
            div().size(px(20.)).flex_shrink_0().rounded_full().bg(ink.track).flex().items_center().justify_center().child(Icon::new(icon_of(m)).size(px(11.)).text_color(ink.quiet))
        }));
    h_flex().size_full().items_center().justify_center().child(pill).into_any_element()
}

/// The expanded form: the activity larger and centred; the music gets its three buttons, a level its full-width line.
fn expanded(a: &Activity, ink: Ink, cx: &mut Context<HyperView>) -> AnyElement {
    let (main, second, level) = words_of(a);
    let head = h_flex()
        .gap(px(10.))
        .items_center()
        .justify_center()
        .child(div().size(px(32.)).flex_shrink_0().rounded_full().bg(ink.accent.opacity(0.18)).flex().items_center().justify_center().child(Icon::new(icon_of(a)).size(px(17.)).text_color(ink.accent)))
        .child(
            v_flex()
                .min_w_0()
                .child(div().truncate().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(main))
                .children(second.map(|s| div().truncate().text_size(px(12.)).text_color(ink.quiet).child(s))),
        );
    let button = |id: &'static str, icon: L, t: rf_win::sysstatus::media::Transport, big: bool| {
        let d = if big { 36.0 } else { 30.0 };
        div()
            .id(id)
            .size(px(d))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .when(big, |b| b.bg(ink.accent))
            .hover(move |s| s.bg(if big { ink.accent.opacity(0.85) } else { ink.track }))
            .child(Icon::new(icon).size(px(if big { 17. } else { 15. })).text_color(if big { gpui_kit::white() } else { ink.text }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                super::transport(t, cx);
            }))
    };
    let mut col = v_flex().size_full().items_center().justify_center().gap(px(12.)).px(px(18.)).child(head);
    if let Activity::Music { playing, .. } = a {
        use rf_win::sysstatus::media::Transport;
        col = col.child(
            h_flex()
                .gap(px(14.))
                .items_center()
                .child(button("hi-prev", L::SkipBack, Transport::Previous, false))
                .child(button("hi-toggle", if *playing { L::Pause } else { L::Play }, Transport::PlayPause, true))
                .child(button("hi-next", L::SkipForward, Transport::Next, false)),
        );
    }
    if let Some(l) = level {
        col = col.child(level_line(l, 260.0, ink));
    }
    col.into_any_element()
}
