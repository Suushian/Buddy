//! Where everything sits inside each of the four views, in logical pixels from the capsule's
//! top-left corner. Views use these rectangles both to paint and to hit-test; keeping them here
//! means the two can never disagree.

use buddy_shapes::Rect;

use crate::state::View;

/// Clickable controls of the extended media view. The whole capsule is also a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hit {
    Prev,
    PlayPause,
    Next,
    /// The progress bar; use [`Layout::seek_fraction`] for where along it.
    Progress,
    /// Anywhere else on the capsule.
    Capsule,
}

/// Padding inside an extended panel.
pub const PAD: f32 = 16.0;

/// The rectangles of one view. Regions a view does not show are `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub view: View,
    /// The whole capsule, `(0, 0, w, h)`.
    pub capsule: Rect,
    pub artwork: Option<Rect>,
    pub title: Option<Rect>,
    pub artist: Option<Rect>,
    pub wave: Option<Rect>,
    pub progress: Option<Rect>,
    /// Elapsed playback time, under the left end of the progress bar.
    pub elapsed: Option<Rect>,
    /// Track length, under the right end of the progress bar.
    pub total: Option<Rect>,
    pub prev: Option<Rect>,
    pub play: Option<Rect>,
    pub next: Option<Rect>,
    pub clock: Option<Rect>,
    pub date: Option<Rect>,
    pub battery: Option<Rect>,
    pub network: Option<Rect>,
}

/// Lays out `view`.
pub fn layout(view: View) -> Layout {
    let (w, h) = view.size();
    let mut l = Layout {
        view,
        capsule: Rect {
            x: 0.0,
            y: 0.0,
            w,
            h,
        },
        artwork: None,
        title: None,
        artist: None,
        wave: None,
        progress: None,
        elapsed: None,
        total: None,
        prev: None,
        play: None,
        next: None,
        clock: None,
        date: None,
        battery: None,
        network: None,
    };
    match view {
        View::CompactIdle => {
            l.clock = Some(Rect {
                x: 10.0,
                y: 0.0,
                w: w - 20.0,
                h,
            });
        }
        View::CompactPlaying => {
            l.wave = Some(Rect {
                x: 14.0,
                y: 8.0,
                w: 22.0,
                h: 20.0,
            });
            l.title = Some(Rect {
                x: 44.0,
                y: 0.0,
                w: w - 44.0 - 14.0,
                h,
            });
        }
        View::ExtendedMedia => {
            l.artwork = Some(Rect {
                x: PAD,
                y: 14.0,
                w: 56.0,
                h: 56.0,
            });
            l.title = Some(Rect {
                x: 84.0,
                y: 16.0,
                w: w - 84.0 - PAD,
                h: 22.0,
            });
            l.artist = Some(Rect {
                x: 84.0,
                y: 42.0,
                w: w - 84.0 - PAD,
                h: 18.0,
            });
            l.wave = Some(Rect {
                x: PAD,
                y: 78.0,
                w: w - 2.0 * PAD,
                h: 18.0,
            });
            l.progress = Some(Rect {
                x: PAD,
                y: 102.0,
                w: w - 2.0 * PAD,
                h: 4.0,
            });
            l.elapsed = Some(Rect {
                x: PAD,
                y: 106.0,
                w: 64.0,
                h: 14.0,
            });
            l.total = Some(Rect {
                x: w - PAD - 64.0,
                y: 106.0,
                w: 64.0,
                h: 14.0,
            });
            // 32×32 buttons centred on the capsule's midline, 16 px apart.
            const BUTTON: f32 = 32.0;
            const GAP: f32 = 16.0;
            const TOP: f32 = 110.0;
            let cx = w / 2.0;
            let step = BUTTON + GAP;
            l.play = Some(Rect {
                x: cx - BUTTON / 2.0,
                y: TOP,
                w: BUTTON,
                h: BUTTON,
            });
            l.prev = Some(Rect {
                x: cx - BUTTON / 2.0 - step,
                y: TOP,
                w: BUTTON,
                h: BUTTON,
            });
            l.next = Some(Rect {
                x: cx + BUTTON / 2.0 + GAP,
                y: TOP,
                w: BUTTON,
                h: BUTTON,
            });
        }
        View::ExtendedIdle => {
            l.clock = Some(Rect {
                x: PAD,
                y: 14.0,
                w: w - 2.0 * PAD,
                h: 44.0,
            });
            l.date = Some(Rect {
                x: PAD,
                y: 58.0,
                w: w - 2.0 * PAD,
                h: 20.0,
            });
            let half = (w - 2.0 * PAD - 12.0) / 2.0;
            l.battery = Some(Rect {
                x: PAD,
                y: 86.0,
                w: half,
                h: 22.0,
            });
            l.network = Some(Rect {
                x: PAD + half + 12.0,
                y: 86.0,
                w: half,
                h: 22.0,
            });
        }
    }
    l
}

impl Layout {
    /// What a click at `(x, y)` hits, or `None` when it falls outside the capsule.
    ///
    /// The progress bar and the three buttons have generous invisible hit areas so they are
    /// comfortable to press on a small capsule.
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if !self.capsule.contains(x, y) {
            return None;
        }
        for (rect, hit) in [
            (self.prev, Hit::Prev),
            (self.play, Hit::PlayPause),
            (self.next, Hit::Next),
        ] {
            if rect.is_some_and(|r| r.inflate(4.0, 4.0).contains(x, y)) {
                return Some(hit);
            }
        }
        if let Some(p) = self.progress {
            // The bar is 4 px tall; give it a 24 px tall band to aim at.
            if p.inflate(0.0, 10.0).contains(x, y) {
                return Some(Hit::Progress);
            }
        }
        Some(Hit::Capsule)
    }

    /// Where along the progress bar `x` is, clamped to `0.0..=1.0`. `None` when there is no bar.
    pub fn seek_fraction(&self, x: f32) -> Option<f32> {
        let p = self.progress?;
        Some(if p.w > 0.0 {
            ((x - p.x) / p.w).clamp(0.0, 1.0)
        } else {
            0.0
        })
    }

    /// All rectangles that carry visible content in this view, in a fixed order.
    pub fn content(&self) -> impl Iterator<Item = Rect> + '_ {
        [
            self.artwork,
            self.title,
            self.artist,
            self.wave,
            self.progress,
            self.elapsed,
            self.total,
            self.prev,
            self.play,
            self.next,
            self.clock,
            self.date,
            self.battery,
            self.network,
        ]
        .into_iter()
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_inside(l: &Layout) {
        for r in l.content() {
            assert!(
                r.x >= 0.0 && r.y >= 0.0 && r.right() <= l.capsule.w && r.bottom() <= l.capsule.h,
                "{:?} sticks out of {}: {r:?}",
                l.view,
                l.view.name()
            );
            assert!(r.w > 0.0 && r.h > 0.0, "{r:?}");
        }
    }

    #[test]
    fn every_view_keeps_its_content_inside_the_capsule() {
        for v in View::ALL {
            let l = layout(v);
            assert_eq!(
                l.capsule,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: v.size().0,
                    h: v.size().1
                }
            );
            assert_inside(&l);
        }
    }

    #[test]
    fn each_view_shows_only_what_it_needs() {
        let idle = layout(View::CompactIdle);
        assert!(idle.clock.is_some());
        assert!(idle.wave.is_none() && idle.title.is_none() && idle.progress.is_none());
        assert_eq!(idle.content().count(), 1);

        let playing = layout(View::CompactPlaying);
        assert!(playing.wave.is_some() && playing.title.is_some());
        assert!(playing.clock.is_none() && playing.prev.is_none());
        assert_eq!(playing.content().count(), 2);

        let media = layout(View::ExtendedMedia);
        assert!(media.artwork.is_some() && media.title.is_some() && media.artist.is_some());
        assert!(media.wave.is_some() && media.progress.is_some());
        assert!(media.elapsed.is_some() && media.total.is_some());
        assert!(media.prev.is_some() && media.play.is_some() && media.next.is_some());
        assert!(media.clock.is_none() && media.battery.is_none());
        assert_eq!(media.content().count(), 10);

        let ext_idle = layout(View::ExtendedIdle);
        assert!(ext_idle.clock.is_some() && ext_idle.date.is_some());
        assert!(ext_idle.battery.is_some() && ext_idle.network.is_some());
        assert!(ext_idle.artwork.is_none() && ext_idle.wave.is_none());
        assert_eq!(ext_idle.content().count(), 4);
    }

    #[test]
    fn extended_media_parts_do_not_collide() {
        let l = layout(View::ExtendedMedia);
        let parts: Vec<(&str, Rect)> = [
            ("artwork", l.artwork),
            ("title", l.title),
            ("artist", l.artist),
            ("wave", l.wave),
            ("progress", l.progress),
            ("elapsed", l.elapsed),
            ("total", l.total),
            ("prev", l.prev),
            ("play", l.play),
            ("next", l.next),
        ]
        .into_iter()
        .map(|(n, r)| (n, r.unwrap()))
        .collect();
        for (i, (na, a)) in parts.iter().enumerate() {
            for (nb, b) in &parts[i + 1..] {
                assert!(!a.overlaps(b), "{na} overlaps {nb}: {a:?} {b:?}");
            }
        }
        // Controls are symmetric around the middle and in order prev, play, next.
        let (prev, play, next) = (l.prev.unwrap(), l.play.unwrap(), l.next.unwrap());
        assert!(prev.right() < play.x && play.right() < next.x);
        assert!((play.cx() - l.capsule.cx()).abs() < 0.01);
        assert!((prev.cx() + next.cx() - l.capsule.w).abs() < 0.01);
        assert_eq!(prev.w, next.w);
    }

    #[test]
    fn compact_playing_puts_the_wave_before_the_title() {
        let l = layout(View::CompactPlaying);
        let (wave, title) = (l.wave.unwrap(), l.title.unwrap());
        assert!(wave.right() <= title.x);
        assert!((wave.cy() - l.capsule.cy()).abs() < 0.01);
        assert!((title.cy() - l.capsule.cy()).abs() < 0.01);
    }

    #[test]
    fn extended_idle_bottom_chips_are_equal_and_apart() {
        let l = layout(View::ExtendedIdle);
        let (b, n) = (l.battery.unwrap(), l.network.unwrap());
        assert_eq!(b.w, n.w);
        assert_eq!(b.y, n.y);
        assert!(b.right() < n.x);
        assert!((n.right() - (l.capsule.w - PAD)).abs() < 0.01);
    }

    #[test]
    fn hits_find_the_controls_and_the_capsule() {
        let l = layout(View::ExtendedMedia);
        let mid = |r: Option<Rect>| {
            let r = r.unwrap();
            (r.cx(), r.cy())
        };
        assert_eq!(l.hit(mid(l.prev).0, mid(l.prev).1), Some(Hit::Prev));
        assert_eq!(l.hit(mid(l.play).0, mid(l.play).1), Some(Hit::PlayPause));
        assert_eq!(l.hit(mid(l.next).0, mid(l.next).1), Some(Hit::Next));
        // Just above the 4 px bar still counts as the progress bar.
        let p = l.progress.unwrap();
        assert_eq!(l.hit(p.cx(), p.y - 8.0), Some(Hit::Progress));
        // Empty glass is the capsule itself.
        assert_eq!(l.hit(40.0, 135.0), Some(Hit::Capsule));
        // Outside the capsule there is nothing.
        assert_eq!(l.hit(-1.0, 10.0), None);
        assert_eq!(l.hit(10.0, 150.0), None);
        // The artwork is not a control of its own.
        let a = l.artwork.unwrap();
        assert_eq!(l.hit(a.cx(), a.cy()), Some(Hit::Capsule));
    }

    #[test]
    fn compact_and_idle_hits_are_the_capsule() {
        for v in [View::CompactIdle, View::CompactPlaying, View::ExtendedIdle] {
            let l = layout(v);
            let (w, h) = v.size();
            assert_eq!(l.hit(w / 2.0, h / 2.0), Some(Hit::Capsule));
            assert_eq!(l.hit(w, 0.0), None);
        }
    }

    #[test]
    fn seek_fraction_maps_the_bar_and_clamps() {
        let l = layout(View::ExtendedMedia);
        let p = l.progress.unwrap();
        assert_eq!(l.seek_fraction(p.x), Some(0.0));
        assert_eq!(l.seek_fraction(p.cx()), Some(0.5));
        assert_eq!(l.seek_fraction(p.right()), Some(1.0));
        assert_eq!(l.seek_fraction(p.x - 50.0), Some(0.0));
        assert_eq!(l.seek_fraction(p.right() + 50.0), Some(1.0));
        assert_eq!(layout(View::CompactIdle).seek_fraction(10.0), None);
    }
}
