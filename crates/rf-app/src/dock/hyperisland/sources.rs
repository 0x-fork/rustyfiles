//! Where HyperIsland's phase-1 alerts come from: the output volume (`sysstatus::audio`), the laptop panel's brightness and the user's
//! volume and media keys (`sysstatus::hyperwatch`). Every callback runs on a thread of its own and only sends a line to the Dock's
//! thread; a source that never answers simply shows nothing.
//!
//! A change of the volume shows only when the user caused it ([`user_caused`]): a volume or media key, or a turn of the wheel over the
//! right island's volume symbol ([`note_user_change`]), at most [`USER_WINDOW_MS`] before. A program's own change (a game, a call
//! ducking the music) shows nothing. The control centre's sliders do not count: the open panel shows the value already (as on the
//! iPhone, where the Control Center's slider brings no volume pop-up).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::StreamExt as _;
use gpui_kit::*;
use rf_win::dock::hyperisland::Activity;
use rf_win::sysstatus::{Subscription, audio, hyperwatch};

use super::Event;

/// How long after a key (or our own control) a change of the volume still counts as the user's.
pub const USER_WINDOW_MS: u64 = 600;

/// Whether a change at `now_ms` is the user's, the last key (or our own control) having been at `last_key_ms`. Pure.
pub fn user_caused(last_key_ms: Option<u64>, now_ms: u64) -> bool {
    last_key_ms.is_some_and(|k| now_ms >= k && now_ms - k <= USER_WINDOW_MS)
}

fn clock_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// When the user last pressed a volume or media key, or changed the volume from the right island (+1, so that 0 means never).
static LAST_USER: AtomicU64 = AtomicU64::new(0);

/// The user changed the volume from the Dock (the wheel over the right island's volume symbol): the change that follows is theirs.
pub fn note_user_change() {
    LAST_USER.store(clock_ms() + 1, Ordering::Relaxed);
}

fn last_user() -> Option<u64> {
    match LAST_USER.load(Ordering::Relaxed) {
        0 => None,
        t => Some(t - 1),
    }
}

/// The subscriptions; dropping them stops every source.
pub struct Sources {
    _audio: Subscription,
    _watch: Subscription,
    _pump: Task<()>,
}

/// Starts the sources; their news reaches `super::apply` on the Dock's thread.
pub fn start(cx: &mut App) -> Sources {
    let (tx, mut rx) = unbounded::<Event>();
    let audio_tx: UnboundedSender<Event> = tx.clone();
    // (the first reading is the state at the start, not a change: it is only remembered)
    let last = std::sync::Mutex::new(None::<(f32, bool)>);
    let audio_sub = audio::subscribe(move |snap| {
        if !snap.available {
            return;
        }
        let now = (snap.volume, snap.muted);
        let mut prev = last.lock().unwrap_or_else(|e| e.into_inner());
        let changed = prev.is_some_and(|p| p != now);
        *prev = Some(now);
        if changed && user_caused(last_user(), clock_ms()) {
            let _ = audio_tx.unbounded_send(Event::Push(Activity::Volume { level: snap.volume, muted: snap.muted }));
        }
    });
    let watch_tx = tx;
    let watch = hyperwatch::start(move |signal| match signal {
        hyperwatch::Signal::UserKey => note_user_change(),
        hyperwatch::Signal::PanelBrightness(v) => {
            let _ = watch_tx.unbounded_send(Event::Push(Activity::Brightness { level: v as f32 / 100.0 }));
        }
    });
    let pump = cx.spawn(async move |cx| {
        // (it ends when the sources are dropped: their senders go with them)
        while let Some(event) = rx.next().await {
            cx.update(|cx| super::apply(event, cx));
        }
    });
    Sources { _audio: audio_sub, _watch: watch, _pump: pump }
}

#[cfg(test)]
mod tests {
    use super::user_caused;

    #[test]
    fn only_changes_right_after_a_key_or_our_control_count() {
        assert!(user_caused(Some(1000), 1500));
        assert!(user_caused(Some(1000), 1600));
        assert!(!user_caused(Some(1000), 1700));
        assert!(!user_caused(None, 5000), "a program's own change shows nothing");
    }
}
