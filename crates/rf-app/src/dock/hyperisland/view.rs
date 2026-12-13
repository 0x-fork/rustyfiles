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
    }
}

/// The words of an activity's compact row, and its level (0 to 1) when it has one.
fn words_of(a: &Activity) -> (String, Option<f32>) {
    let pct = |v: f32| format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as i32);
    match a {
        Activity::Volume { muted: true, .. } => (t!("Sessiz").to_string(), Some(0.0)),
        Activity::Volume { level, .. } => (pct(*level), Some(*level)),
        Activity::Brightness { level } => (pct(*level), Some(*level)),
        Activity::Headset { name, battery } => (battery.map_or_else(|| name.clone(), |b| format!("{name} · {b}%")), None),
        Activity::Power { plugged: true, percent, .. } => (percent.map_or_else(|| t!("Şarj oluyor").to_string(), |p| format!("{} · {p}%", t!("Şarj oluyor"))), None),
        Activity::Power { low: true, percent, .. } => (percent.map_or_else(|| t!("Pil azaldı").to_string(), |p| format!("{} · {p}%", t!("Pil azaldı"))), None),
        Activity::Power { percent, .. } => (percent.map_or_else(|| t!("Pilde").to_string(), |p| format!("{} · {p}%", t!("Pilde"))), None),
        Activity::Language { code } => (code.clone(), None),
        Activity::SafeToRemove { letter, label } => (format!("{} ({letter}:) {}", label, t!("çıkarılabilir")), None),
    }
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
        let (text, secondary) = (look.pal.text().hsla(), look.pal.text_secondary().hsla());
        let accent: Hsla = look.accent.into();
        let (form, compact, minimal) = super::model(cx).map_or((Form::Hidden, None, None), |m| (m.form(), m.compact().cloned(), m.minimal().cloned()));
        let Some(a) = compact else {
            return div().size_full().into_any_element();
        };
        let (words, level) = words_of(&a);
        let bar = |w: f32| {
            div().h(px(4.)).w(px(w)).rounded(px(2.)).bg(secondary.opacity(0.3)).child(div().h_full().rounded(px(2.)).bg(accent).w(px(w * level.unwrap_or(0.0).clamp(0.0, 1.0))))
        };
        let row = h_flex()
            .size_full()
            .px(px(14.))
            .gap(px(10.))
            .items_center()
            .child(Icon::new(icon_of(&a)).size(px(18.)).flex_shrink_0().text_color(text))
            .when(level.is_some(), |d| d.child(bar(if form == Form::Expanded { 220.0 } else { 110.0 })))
            .child(div().flex_1().min_w_0().truncate().text_color(text).child(words))
            .children(minimal.as_ref().map(|m| {
                div().size(px(28.)).flex_shrink_0().rounded_full().bg(secondary.opacity(0.18)).flex().items_center().justify_center().child(Icon::new(icon_of(m)).size(px(14.)).text_color(text))
            }));
        let body = if form == Form::Expanded {
            v_flex().size_full().p(px(14.)).gap(px(8.)).child(row.h(px(36.))).into_any_element()
        } else {
            row.into_any_element()
        };
        div()
            .id("hyperisland")
            .relative()
            .size_full()
            .children(grown.map(|g| super::super::grow_view::wash(&g, fill)))
            .when(alone, |d| d.rounded_full().bg(fill))
            .text_size(px(13.))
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
