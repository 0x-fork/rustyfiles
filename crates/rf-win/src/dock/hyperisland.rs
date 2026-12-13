//! HyperIsland's rules: which activity the Dock's middle island shows above its icons, for how long, and in which form. Pure: the
//! time is an argument, so the rules are the same on any machine and in tests. Design: notes/design/2026-12-13-hyperisland.md.
//!
//! * AN ACTIVITY is something that happened (the volume changed, a headset connected...). One of each kind is kept: a new one of a
//!   kind already there replaces it and starts its time again, so a volume key held down is ONE alert that follows the level and ends
//!   a moment after the last change, never a stack of alerts.
//! * THE FORMS follow Apple's Dynamic Island: the newest activity in the compact place, the one before it as a small circle beside it
//!   (never more than two on screen; a double click brings the others round), and the expanded form on the user's click, which stays
//!   until it is put back (the times start again then, so nothing vanishes the moment it is let go).
//! * THE TIMES (design, "My calls"): volume and brightness 1.5 s after the last change, the other phase-1 alerts 3 s.

/// Something HyperIsland shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Activity {
    /// The output volume, 0.0 to 1.0.
    Volume { level: f32, muted: bool },
    /// The screen's brightness, 0.0 to 1.0.
    Brightness { level: f32 },
    /// A Bluetooth headset connected (its battery when it reports one).
    Headset { name: String, battery: Option<u8> },
    /// The charger was plugged or unplugged, or the battery is low.
    Power { plugged: bool, percent: Option<u8>, low: bool },
    /// The keyboard language changed: its short code (TR, EN...).
    Language { code: String },
    /// A drive may be pulled out now.
    SafeToRemove { letter: char, label: String },
}

/// The kind of an activity: one of each kind is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Volume,
    Brightness,
    Headset,
    Power,
    Language,
    SafeToRemove,
}

impl Activity {
    pub fn kind(&self) -> Kind {
        match self {
            Activity::Volume { .. } => Kind::Volume,
            Activity::Brightness { .. } => Kind::Brightness,
            Activity::Headset { .. } => Kind::Headset,
            Activity::Power { .. } => Kind::Power,
            Activity::Language { .. } => Kind::Language,
            Activity::SafeToRemove { .. } => Kind::SafeToRemove,
        }
    }
}

/// How long an activity of `kind` stays after it last changed, in ms.
pub fn duration_ms(kind: Kind) -> u64 {
    match kind {
        Kind::Volume | Kind::Brightness => 1500,
        Kind::Headset | Kind::Power | Kind::Language | Kind::SafeToRemove => 3000,
    }
}

/// What is on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Hidden,
    /// One activity.
    Compact,
    /// One activity and, beside it, the circle of the one before it.
    CompactAndMinimal,
    /// The compact one opened on the user's click.
    Expanded,
}

/// The activities and the form. Newest first.
#[derive(Debug, Clone, Default)]
pub struct Island {
    live: Vec<(Activity, u64)>,
    expanded: bool,
}

impl Island {
    pub fn new() -> Island {
        Island::default()
    }

    /// `a` happened at `now_ms`: it takes the compact place (replacing one of its kind) and its time starts again.
    pub fn push(&mut self, a: Activity, now_ms: u64) {
        let kind = a.kind();
        self.live.retain(|(x, _)| x.kind() != kind);
        self.live.insert(0, (a, now_ms + duration_ms(kind)));
    }

    /// Lets the times run to `now_ms`: what is over goes. True when something went. Nothing goes while expanded.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.expanded {
            return false;
        }
        let before = self.live.len();
        self.live.retain(|(_, until)| *until > now_ms);
        self.live.len() != before
    }

    pub fn form(&self) -> Form {
        match (self.live.len(), self.expanded) {
            (0, _) => Form::Hidden,
            (_, true) => Form::Expanded,
            (1, false) => Form::Compact,
            _ => Form::CompactAndMinimal,
        }
    }

    pub fn compact(&self) -> Option<&Activity> {
        self.live.first().map(|(a, _)| a)
    }

    pub fn minimal(&self) -> Option<&Activity> {
        if self.expanded { None } else { self.live.get(1).map(|(a, _)| a) }
    }

    /// The double click: the next activity takes the compact place (with its full time), the compact one goes to the end.
    pub fn cycle(&mut self, now_ms: u64) {
        if self.live.len() < 2 {
            return;
        }
        self.live.rotate_left(1);
        let kind = self.live[0].0.kind();
        self.live[0].1 = self.live[0].1.max(now_ms + duration_ms(kind));
    }

    /// The user's click: the compact activity opens and nothing times out until [`Island::collapse`].
    pub fn expand(&mut self) {
        if !self.live.is_empty() {
            self.expanded = true;
        }
    }

    /// Put back (Escape, a click elsewhere): every activity gets its full time from `now_ms`.
    pub fn collapse(&mut self, now_ms: u64) {
        if !self.expanded {
            return;
        }
        self.expanded = false;
        for (a, until) in &mut self.live {
            *until = now_ms + duration_ms(a.kind());
        }
    }

    /// When the next activity is over (`None`: nothing will change by itself: empty, or expanded).
    pub fn next_deadline(&self) -> Option<u64> {
        if self.expanded { None } else { self.live.iter().map(|(_, until)| *until).min() }
    }

    /// Everything goes at once (the switch turned off, the Dock closing).
    pub fn clear(&mut self) {
        self.live.clear();
        self.expanded = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_alert_lasts_a_second_and_a_half_after_the_last_change() {
        let mut i = Island::new();
        i.push(Activity::Volume { level: 0.5, muted: false }, 0);
        i.push(Activity::Volume { level: 0.6, muted: false }, 1000);
        assert!(!i.tick(2400));
        assert_eq!(i.form(), Form::Compact);
        assert!(i.tick(2500));
        assert_eq!(i.form(), Form::Hidden);
    }

    #[test]
    fn the_newer_kind_takes_the_compact_place_and_the_older_becomes_minimal() {
        let mut i = Island::new();
        i.push(Activity::Power { plugged: true, percent: Some(40), low: false }, 0);
        i.push(Activity::Volume { level: 0.3, muted: false }, 100);
        assert_eq!(i.form(), Form::CompactAndMinimal);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Volume));
        assert_eq!(i.minimal().map(Activity::kind), Some(Kind::Power));
        i.tick(1600);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Power));
        assert_eq!(i.form(), Form::Compact);
    }

    #[test]
    fn never_more_than_two_on_screen_and_cycle_brings_the_others() {
        let mut i = Island::new();
        i.push(Activity::Language { code: "TR".into() }, 0);
        i.push(Activity::Power { plugged: false, percent: Some(80), low: false }, 10);
        i.push(Activity::Volume { level: 0.2, muted: false }, 20);
        assert_eq!(i.form(), Form::CompactAndMinimal);
        i.cycle(30);
        assert_eq!(i.compact().map(Activity::kind), Some(Kind::Power));
    }

    #[test]
    fn an_expanded_island_does_not_time_out_until_collapsed() {
        let mut i = Island::new();
        i.push(Activity::Brightness { level: 0.7 }, 0);
        i.expand();
        assert!(!i.tick(10_000));
        assert_eq!(i.form(), Form::Expanded);
        i.collapse(10_000);
        i.tick(10_000 + 1500);
        assert_eq!(i.form(), Form::Hidden);
    }

    #[test]
    fn nothing_left_means_no_deadline() {
        assert_eq!(Island::new().next_deadline(), None);
    }
}
