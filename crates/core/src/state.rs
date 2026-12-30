//! The state machine: which of the four views the island shows, and why.
//!
//! It knows nothing about time, hover delays or Windows; the shell feeds it what happened and
//! animates whatever change comes out.

/// One of the four things the island can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// Small capsule with the clock (`120×36`).
    CompactIdle,
    /// Small capsule with the wave and track title (`248×36`).
    CompactPlaying,
    /// Extended panel with artwork, controls and progress (`320×150`).
    ExtendedMedia,
    /// Extended panel with clock, date, battery and network (`320×120`).
    ExtendedIdle,
}

impl View {
    pub const ALL: [View; 4] = [
        View::CompactIdle,
        View::CompactPlaying,
        View::ExtendedMedia,
        View::ExtendedIdle,
    ];

    /// Logical size of the capsule in pixels.
    pub const fn size(self) -> (f32, f32) {
        match self {
            View::CompactIdle => (120.0, 36.0),
            View::CompactPlaying => (248.0, 36.0),
            View::ExtendedMedia => (320.0, 150.0),
            View::ExtendedIdle => (320.0, 120.0),
        }
    }

    /// Corner radius of the capsule.
    pub const fn radius(self) -> f32 {
        match self {
            View::CompactIdle | View::CompactPlaying => 18.0,
            View::ExtendedMedia | View::ExtendedIdle => 26.0,
        }
    }

    pub const fn extended(self) -> bool {
        matches!(self, View::ExtendedMedia | View::ExtendedIdle)
    }

    /// Whether this view shows media (as opposed to the clock and status).
    pub const fn media(self) -> bool {
        matches!(self, View::CompactPlaying | View::ExtendedMedia)
    }

    pub const fn name(self) -> &'static str {
        match self {
            View::CompactIdle => "compact-idle",
            View::CompactPlaying => "compact-playing",
            View::ExtendedMedia => "extended-media",
            View::ExtendedIdle => "extended-idle",
        }
    }
}

/// Something that happened to the island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// A media session is present (playing or paused) or has gone away.
    Media { present: bool, playing: bool },
    /// The pointer entered or left the capsule.
    Hover(bool),
    /// The capsule was clicked: opens it and pins it, or releases the pin.
    Click,
    /// A click landed outside the capsule: closes an unpinned-open island and drops the pin.
    OutsideClick,
}

/// The state of the island, independent of the operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    media: bool,
    playing: bool,
    hovered: bool,
    pinned: bool,
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// Closed on the idle capsule, at rest.
    pub const fn new() -> Self {
        Self {
            media: false,
            playing: false,
            hovered: false,
            pinned: false,
        }
    }

    /// Applies an event and returns the view now shown.
    pub fn apply(&mut self, input: Input) -> View {
        match input {
            Input::Media { present, playing } => {
                self.media = present;
                self.playing = present && playing;
            }
            Input::Hover(hovered) => self.hovered = hovered,
            Input::Click => self.pinned = !self.pinned,
            Input::OutsideClick => {
                self.pinned = false;
                self.hovered = false;
            }
        }
        self.view()
    }

    /// The view for the current state.
    pub const fn view(&self) -> View {
        let open = self.pinned || self.hovered;
        match (open, self.media) {
            (true, true) => View::ExtendedMedia,
            (true, false) => View::ExtendedIdle,
            (false, true) => View::CompactPlaying,
            (false, false) => View::CompactIdle,
        }
    }

    pub const fn media_present(&self) -> bool {
        self.media
    }

    pub const fn playing(&self) -> bool {
        self.playing
    }

    pub const fn hovered(&self) -> bool {
        self.hovered
    }

    pub const fn pinned(&self) -> bool {
        self.pinned
    }

    /// Whether the capsule is extended, and therefore whether an outside click does anything.
    pub const fn extended(&self) -> bool {
        self.view().extended()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEDIA_ON: Input = Input::Media {
        present: true,
        playing: true,
    };
    const MEDIA_PAUSED: Input = Input::Media {
        present: true,
        playing: false,
    };
    const MEDIA_GONE: Input = Input::Media {
        present: false,
        playing: false,
    };

    #[test]
    fn starts_compact_idle() {
        let s = State::new();
        assert_eq!(s.view(), View::CompactIdle);
        assert!(!s.media_present() && !s.playing() && !s.pinned() && !s.hovered());
    }

    #[test]
    fn media_turns_the_compact_capsule_into_the_player() {
        let mut s = State::new();
        assert_eq!(s.apply(MEDIA_ON), View::CompactPlaying);
        assert!(s.playing());
        assert_eq!(s.apply(MEDIA_PAUSED), View::CompactPlaying);
        assert!(!s.playing());
        assert_eq!(s.apply(MEDIA_GONE), View::CompactIdle);
        assert!(!s.media_present());
    }

    #[test]
    fn hovering_opens_the_matching_extended_view() {
        let mut s = State::new();
        assert_eq!(s.apply(Input::Hover(true)), View::ExtendedIdle);
        assert_eq!(s.apply(Input::Hover(false)), View::CompactIdle);

        s.apply(MEDIA_ON);
        assert_eq!(s.apply(Input::Hover(true)), View::ExtendedMedia);
        // Media stopping while open falls back to the idle panel rather than slamming shut.
        assert_eq!(s.apply(MEDIA_GONE), View::ExtendedIdle);
        assert_eq!(s.apply(Input::Hover(false)), View::CompactIdle);
    }

    #[test]
    fn click_pins_and_unpins() {
        let mut s = State::new();
        s.apply(MEDIA_ON);
        assert_eq!(s.apply(Input::Click), View::ExtendedMedia);
        assert!(s.pinned());
        // Leaving with the pointer keeps it open.
        assert_eq!(s.apply(Input::Hover(true)), View::ExtendedMedia);
        assert_eq!(s.apply(Input::Hover(false)), View::ExtendedMedia);
        // Clicking again releases the pin, and with no hover it closes.
        assert_eq!(s.apply(Input::Click), View::CompactPlaying);
        assert!(!s.pinned());
    }

    #[test]
    fn outside_click_closes_and_clears_hover() {
        let mut s = State::new();
        s.apply(MEDIA_ON);
        s.apply(Input::Click);
        assert_eq!(s.apply(Input::OutsideClick), View::CompactPlaying);
        assert!(!s.pinned() && !s.hovered());

        // With the pointer still over the capsule, the next hover event reopens it.
        s.apply(Input::Hover(true));
        assert_eq!(s.view(), View::ExtendedMedia);
        assert_eq!(s.apply(Input::OutsideClick), View::CompactPlaying);
        assert!(!s.hovered());
    }

    #[test]
    fn a_pinned_island_stays_open_when_media_changes() {
        let mut s = State::new();
        s.apply(Input::Click);
        assert_eq!(s.view(), View::ExtendedIdle);
        assert_eq!(s.apply(MEDIA_ON), View::ExtendedMedia);
        assert_eq!(s.apply(MEDIA_GONE), View::ExtendedIdle);
        assert!(s.pinned());
        assert_eq!(s.apply(Input::OutsideClick), View::CompactIdle);
    }

    #[test]
    fn every_view_has_its_own_name_and_size() {
        let mut names = std::collections::BTreeSet::new();
        for v in View::ALL {
            assert!(names.insert(v.name()));
            let (w, h) = v.size();
            assert!(
                w >= 2.0 * v.radius(),
                "{}: {w} wide, radius {}",
                v.name(),
                v.radius()
            );
            assert!(
                v.radius() <= h / 2.0,
                "{}: {h} tall, radius {}",
                v.name(),
                v.radius()
            );
            assert_eq!(
                v.extended(),
                !matches!(v, View::CompactIdle | View::CompactPlaying)
            );
        }
        assert_eq!(View::CompactIdle.size(), (120.0, 36.0));
        assert_eq!(View::CompactPlaying.size(), (248.0, 36.0));
        assert_eq!(View::ExtendedMedia.size(), (320.0, 150.0));
        assert_eq!(View::ExtendedIdle.size(), (320.0, 120.0));
        assert!(!View::CompactIdle.media() && View::CompactPlaying.media());
        assert!(View::ExtendedMedia.media() && !View::ExtendedIdle.media());
    }
}
