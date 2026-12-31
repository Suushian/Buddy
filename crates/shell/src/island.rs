//! The island: the four views wired to the real media session, the clock, battery and network.
//!
//! [`run`] opens the click-through overlay, starts the SMTC media worker and the tray icon, and
//! runs the message loop until Quit is chosen. A 100 ms thread timer wakes the loop so media
//! updates, the clock, battery/network readings and playback progress stay current.

use buddy_compose::{
    Align, Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Painter, Shape, TextStyle,
};
use buddy_core::{layout, Hit, Input, State, View};
use buddy_motion::Motion;
use buddy_platform::media::{Command, Media};
use buddy_platform::status::{self, Network, Power};
use buddy_platform::{
    dpi, Artwork, HitArea, Instance, Overlay, OverlayEvent, OverlayOptions, Tray, TrayCommand,
    TrayEvent, Update,
};
use buddy_shapes::{accent, rect, Palette};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, PostQuitMessage, SetTimer, SystemParametersInfoW,
    TranslateMessage, MSG, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::format::{
    clock_text, date_text, network_text, power_text, progress_permille, seek_target, track_labels,
    wave_heights,
};

/// The overlay window, wide enough for the longest capsule plus its shadow margin.
const OVERLAY: (f32, f32) = (360.0, 200.0);
const MARGIN_TOP: f32 = 6.0;
/// Distance from the overlay's top edge to the capsule.
const TOP: f32 = 8.0;
/// How often the message loop wakes up.
const TICK_MS: u32 = 100;
/// How often the battery and network are re-read.
const STATUS_INTERVAL: Duration = Duration::from_millis(2000);

const WAVE_COMPACT: usize = 5;
const WAVE_EXTENDED: usize = 31;

/// Index of a view in the layer array.
fn view_index(view: View) -> usize {
    match view {
        View::CompactIdle => 0,
        View::CompactPlaying => 1,
        View::ExtendedMedia => 2,
        View::ExtendedIdle => 3,
    }
}

/// Top-left corner of a view's capsule inside the overlay, in logical pixels.
fn placement(view: View) -> (f32, f32) {
    let (w, _) = view.size();
    ((OVERLAY.0 - w) / 2.0, TOP)
}

fn shape_for(view: View, scale: f32) -> Shape {
    let (w, h) = view.size();
    let (x, y) = placement(view);
    Shape::new(
        x * scale,
        y * scale,
        w * scale,
        h * scale,
        view.radius() * scale,
    )
}

fn hit_for(view: View) -> HitArea {
    let (w, h) = view.size();
    let (x, y) = placement(view);
    HitArea::new(x, y, w, h, view.radius())
}

/// Everything painted into the layers besides colour and progress.
#[derive(Clone, Debug, Default, PartialEq)]
struct Scene {
    clock: String,
    date: String,
    power: String,
    online: bool,
    title: String,
    artist: String,
    playing: bool,
    can_prev: bool,
    can_next: bool,
    /// Identity of the cover art; at most one palette and bitmap belong to it.
    artwork: Option<usize>,
}

/// Builds the scene from the latest media snapshot and the current clock and status.
fn build_scene(
    update: Option<&Update>,
    time: &SYSTEMTIME,
    power: &Power,
    network: &Network,
) -> Scene {
    let track = update.and_then(|update| update.track.as_ref());
    let (title, artist, playing, can_prev, can_next, artwork) = match track {
        Some(track) => {
            let (title, artist) = track_labels(&track.title, &track.artist);
            (
                title,
                artist,
                track.playing,
                track.can_previous,
                track.can_next,
                track
                    .artwork
                    .as_ref()
                    .map(|artwork| Arc::as_ptr(artwork) as usize),
            )
        }
        None => (String::new(), String::new(), false, false, false, None),
    };
    Scene {
        clock: clock_text(time.wHour, time.wMinute),
        date: date_text(time.wYear, time.wMonth, time.wDay, time.wDayOfWeek),
        power: power_text(power),
        online: network.online,
        title,
        artist,
        playing,
        can_prev,
        can_next,
        artwork,
    }
}

/// Whether Windows asks for reduced motion (`SPI_GETCLIENTAREAANIMATION` is off).
fn reduced_motion() -> bool {
    let mut enabled = BOOL::default();
    let queried = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast::<std::ffi::c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    queried.is_ok() && !enabled.as_bool()
}

/// The glass capsule and its four painted views.
struct Island {
    gfx: Rc<Gfx>,
    glass: Glass,
    layers: [Layer; 4],
    palette: Palette,
    motion: Motion,
    scale: f32,
    scene: Scene,
    progress: u16,
    artwork: Option<Arc<Artwork>>,
    bitmap: Option<Rc<Bitmap>>,
    shown: Option<View>,
    dirty: [bool; 4],
}

impl Island {
    fn new(overlay: &Overlay, motion: Motion) -> Result<Self> {
        let gfx = Gfx::new()?;
        let root = crate::host::attach(&gfx, overlay.hwnd())?;
        let scale = overlay.scale();
        let palette = Palette::neutral(true);
        let style = GlassStyle::new(&gfx, Backdrop::Live, scale, 0.65)?;
        let glass = Glass::new(&gfx, (OVERLAY.0 * scale, OVERLAY.1 * scale))?;
        glass.style(&style, &palette)?;
        let layers = [gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?];
        for layer in &layers {
            glass.content.Children()?.InsertAtTop(&layer.visual)?;
        }
        glass.show()?;
        root.Children()?.InsertAtTop(&glass.root)?;
        Ok(Self {
            gfx,
            glass,
            layers,
            palette,
            motion,
            scale,
            scene: Scene::default(),
            progress: 0,
            artwork: None,
            bitmap: None,
            shown: None,
            dirty: [true; 4],
        })
    }

    /// Applies the current palette and backdrop at the current scale.
    fn apply_style(&self) -> Result<()> {
        let style = GlassStyle::new(&self.gfx, Backdrop::Live, self.scale, 0.65)?;
        self.glass.style(&style, &self.palette)
    }

    /// Shows `view`, animating the capsule between views unless `animate` is false or motion is
    /// reduced.
    fn show_view(&mut self, view: View, animate: bool) -> Result<()> {
        if self.shown == Some(view) {
            return Ok(());
        }
        let previous = self.shown.replace(view);
        let index = view_index(view);
        for (i, layer) in self.layers.iter().enumerate() {
            layer.visual.SetIsVisible(i == index)?;
        }
        self.dirty[index] = true;
        let shape = shape_for(view, self.scale);
        match previous {
            Some(old) if animate => {
                let (ow, oh) = old.size();
                let (nw, nh) = view.size();
                let spring = if nw * nh > ow * oh {
                    self.motion.open()
                } else {
                    self.motion.close()
                };
                self.glass.move_to(shape, spring)?;
            }
            _ => self.glass.set_shape(shape)?,
        }
        Ok(())
    }

    /// Takes a new scene, progress and cover art, and repaints whatever changed.
    fn update(
        &mut self,
        scene: Scene,
        progress: u16,
        artwork: Option<Arc<Artwork>>,
        view: View,
        animate: bool,
    ) -> Result<()> {
        let artwork_changed = match (&self.artwork, &artwork) {
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
            (None, None) => false,
            _ => true,
        };
        if artwork_changed {
            self.bitmap = artwork
                .as_ref()
                .map(|artwork| Bitmap::new(artwork.width, artwork.height, artwork.bgra.clone()));
            self.palette = artwork
                .as_ref()
                .and_then(|artwork| accent(&artwork.rgba()))
                .map(|color| Palette::new(true, color, 0.62))
                .unwrap_or_else(|| Palette::neutral(true));
            self.artwork = artwork;
            self.apply_style()?;
            self.dirty = [true; 4];
        }
        if scene != self.scene {
            self.scene = scene;
            self.dirty = [true; 4];
        }
        if progress != self.progress {
            self.progress = progress;
            self.dirty[view_index(View::ExtendedMedia)] = true;
        }
        self.show_view(view, animate)?;
        self.paint_dirty()
    }

    fn paint_dirty(&mut self) -> Result<()> {
        for view in View::ALL {
            let index = view_index(view);
            if !self.dirty[index] {
                continue;
            }
            let (w, h) = view.size();
            let scale = self.scale;
            let scene = &self.scene;
            let palette = &self.palette;
            let bitmap = self.bitmap.as_ref();
            let progress = self.progress;
            self.layers[index].paint(w, h, scale, |p| {
                paint_view(view, p, scene, palette, bitmap, progress);
            })?;
            self.dirty[index] = false;
        }
        Ok(())
    }

    /// Repaints everything for a new display scale and snaps the capsule to its new place.
    fn resize(&mut self, scale: f32) -> Result<()> {
        self.scale = scale;
        self.glass
            .resize_overlay(OVERLAY.0 * scale, OVERLAY.1 * scale)?;
        self.apply_style()?;
        self.dirty = [true; 4];
        if let Some(view) = self.shown {
            self.glass.set_shape(shape_for(view, scale))?;
        }
        Ok(())
    }
}

fn paint_view(
    view: View,
    p: &mut Painter<'_>,
    scene: &Scene,
    palette: &Palette,
    bitmap: Option<&Rc<Bitmap>>,
    progress: u16,
) {
    let l = layout(view);
    match view {
        View::CompactIdle => {
            if let Some(area) = l.clock {
                p.text(
                    &scene.clock,
                    area,
                    TextStyle::new(16.0, 600, palette.text).align(Align::Center),
                );
            }
        }
        View::CompactPlaying => {
            if let Some(area) = l.wave {
                p.wave(
                    area,
                    &wave_heights(WAVE_COMPACT, scene.playing),
                    palette.accent,
                );
            }
            if let Some(area) = l.title {
                p.text(&scene.title, area, TextStyle::new(14.0, 600, palette.text));
            }
        }
        View::ExtendedMedia => paint_media(p, &l, scene, palette, bitmap, progress),
        View::ExtendedIdle => paint_idle(p, &l, scene, palette),
    }
}

fn paint_media(
    p: &mut Painter<'_>,
    l: &buddy_core::Layout,
    scene: &Scene,
    palette: &Palette,
    bitmap: Option<&Rc<Bitmap>>,
    progress: u16,
) {
    if let Some(area) = l.artwork {
        match bitmap {
            Some(bitmap) => p.image(bitmap, area, 12.0, 1.0),
            None => {
                p.fill(area, 12.0, palette.accent);
                let (cx, cy) = (area.cx(), area.cy());
                p.circle(cx, cy, area.w * 0.23, palette.on_accent.alpha(0.22));
                p.polygon(
                    &[(cx - 5.0, cy - 8.0), (cx - 5.0, cy + 8.0), (cx + 9.0, cy)],
                    palette.on_accent,
                );
            }
        }
    }
    if let Some(area) = l.title {
        p.text(&scene.title, area, TextStyle::new(15.5, 600, palette.text));
    }
    if let Some(area) = l.artist {
        p.text(&scene.artist, area, TextStyle::new(12.0, 400, palette.dim));
    }
    if let Some(area) = l.wave {
        p.wave(
            area,
            &wave_heights(WAVE_EXTENDED, scene.playing),
            palette.accent,
        );
    }
    if let Some(area) = l.progress {
        p.fill(area, 2.0, palette.track);
        let fraction = progress.min(1000) as f32 / 1000.0;
        if fraction > 0.0 {
            p.fill(
                rect(area.x, area.y, area.w * fraction, area.h),
                2.0,
                palette.accent,
            );
        }
    }
    paint_controls(p, l, scene, palette);
}

fn paint_controls(p: &mut Painter<'_>, l: &buddy_core::Layout, scene: &Scene, palette: &Palette) {
    if let Some(area) = l.prev {
        let (cx, cy) = (area.cx(), area.cy());
        let color = if scene.can_prev {
            palette.text
        } else {
            palette.faint
        };
        p.fill(rect(cx - 9.0, cy - 6.0, 2.5, 12.0), 1.2, color);
        p.polygon(
            &[(cx + 8.0, cy - 6.0), (cx + 8.0, cy + 6.0), (cx - 3.0, cy)],
            color,
        );
    }
    if let Some(area) = l.play {
        let (cx, cy) = (area.cx(), area.cy());
        p.circle(cx, cy, 15.0, palette.raised);
        if scene.playing {
            p.fill(rect(cx - 5.5, cy - 6.5, 3.5, 13.0), 1.5, palette.text);
            p.fill(rect(cx + 2.0, cy - 6.5, 3.5, 13.0), 1.5, palette.text);
        } else {
            p.polygon(
                &[(cx - 4.0, cy - 7.0), (cx - 4.0, cy + 7.0), (cx + 7.0, cy)],
                palette.text,
            );
        }
    }
    if let Some(area) = l.next {
        let (cx, cy) = (area.cx(), area.cy());
        let color = if scene.can_next {
            palette.text
        } else {
            palette.faint
        };
        p.polygon(
            &[(cx - 8.0, cy - 6.0), (cx - 8.0, cy + 6.0), (cx + 3.0, cy)],
            color,
        );
        p.fill(rect(cx + 6.5, cy - 6.0, 2.5, 12.0), 1.2, color);
    }
}

fn paint_idle(p: &mut Painter<'_>, l: &buddy_core::Layout, scene: &Scene, palette: &Palette) {
    if let Some(area) = l.clock {
        p.text(&scene.clock, area, TextStyle::new(34.0, 600, palette.text));
    }
    if let Some(area) = l.date {
        p.text(&scene.date, area, TextStyle::new(13.0, 400, palette.dim));
    }
    if let Some(area) = l.battery {
        p.fill(area, area.h / 2.0, palette.card);
        let text = rect(area.x + 12.0, area.y, area.w - 12.0, area.h);
        p.text(&scene.power, text, TextStyle::new(12.0, 600, palette.text));
    }
    if let Some(area) = l.network {
        p.fill(area, area.h / 2.0, palette.card);
        let dot = if scene.online {
            palette.accent
        } else {
            palette.faint
        };
        p.circle(area.x + 14.0, area.cy(), 3.0, dot);
        let text = rect(area.x + 24.0, area.y, area.w - 24.0, area.h);
        p.text(
            network_text(&Network {
                online: scene.online,
            }),
            text,
            TextStyle::new(12.0, 600, palette.text),
        );
    }
}

/// Opens the island and runs its message loop until Quit in the tray menu.
pub fn run() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    dpi::enable_per_monitor_v2()?;
    let Some(_instance) = Instance::acquire()? else {
        println!("buddy is already running");
        return Ok(());
    };

    let mut overlay = Overlay::new(OverlayOptions {
        width: OVERLAY.0,
        height: OVERLAY.1,
        margin_top: MARGIN_TOP,
    })?;
    let media = Media::start()?;
    let mut island = Island::new(
        &overlay,
        Motion {
            reduced: reduced_motion(),
        },
    )?;
    let mut state = State::new();
    let mut view = state.view();
    let mut update: Option<Update> = None;
    let (mut power, mut network) = status::sample();
    let mut last_status = Instant::now();

    island.update(
        build_scene(
            update.as_ref(),
            &unsafe { GetLocalTime() },
            &power,
            &network,
        ),
        0,
        None,
        view,
        false,
    )?;
    overlay.set_hit_area(hit_for(view))?;
    overlay.show()?;
    let tray = Tray::new()?;

    let timer = unsafe { SetTimer(None, 0, TICK_MS, None) };
    if timer == 0 {
        return Err(Error::from_thread());
    }

    let mut message = MSG::default();
    loop {
        let got = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if got.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        while let Some(event) = overlay.poll() {
            match event {
                OverlayEvent::Hover(hovered) => {
                    state.apply(Input::Hover(hovered));
                }
                OverlayEvent::Click { x, y } => {
                    let (ox, oy) = placement(view);
                    let (lx, ly) = (x - ox, y - oy);
                    let l = layout(view);
                    match l.hit(lx, ly) {
                        Some(Hit::PlayPause) => {
                            if update.as_ref().and_then(|u| u.track.as_ref()).is_some() {
                                let _ = media.send(Command::Toggle);
                            }
                        }
                        Some(Hit::Prev) => {
                            if update
                                .as_ref()
                                .and_then(|u| u.track.as_ref())
                                .is_some_and(|track| track.can_previous)
                            {
                                let _ = media.send(Command::Previous);
                            }
                        }
                        Some(Hit::Next) => {
                            if update
                                .as_ref()
                                .and_then(|u| u.track.as_ref())
                                .is_some_and(|track| track.can_next)
                            {
                                let _ = media.send(Command::Next);
                            }
                        }
                        Some(Hit::Progress) => {
                            if let Some(track) = update
                                .as_ref()
                                .and_then(|u| u.track.as_ref())
                                .filter(|track| track.can_seek)
                            {
                                if let Some(fraction) = l.seek_fraction(lx) {
                                    if let Some(target) = seek_target(fraction, track.duration_ms) {
                                        let _ = media.send(Command::Seek(target));
                                    }
                                }
                            }
                        }
                        Some(Hit::Capsule) | None => {
                            state.apply(Input::Click);
                        }
                    }
                }
                OverlayEvent::OutsideClick => {
                    state.apply(Input::OutsideClick);
                }
                OverlayEvent::ScaleChanged(scale) => {
                    island.resize(scale)?;
                    overlay.set_hit_area(hit_for(view))?;
                }
            }
        }

        while let Some(event) = tray.poll() {
            match event {
                TrayEvent::Activate | TrayEvent::Command(TrayCommand::Show) => {
                    overlay.show()?;
                }
                TrayEvent::Command(TrayCommand::Quit) => unsafe {
                    PostQuitMessage(0);
                },
            }
        }

        while let Some(next) = media.poll() {
            let present = next.track.is_some();
            let playing = next.track.as_ref().is_some_and(|track| track.playing);
            update = Some(next);
            state.apply(Input::Media { present, playing });
        }

        if last_status.elapsed() >= STATUS_INTERVAL {
            let (next_power, next_network) = status::sample();
            power = next_power;
            network = next_network;
            last_status = Instant::now();
        }

        let now = Instant::now();
        let scene = build_scene(
            update.as_ref(),
            &unsafe { GetLocalTime() },
            &power,
            &network,
        );
        let progress = update
            .as_ref()
            .map(|update| {
                let duration = update
                    .track
                    .as_ref()
                    .map(|track| track.duration_ms)
                    .unwrap_or(0);
                progress_permille(update.position_ms(now), duration)
            })
            .unwrap_or(0);
        let artwork = update
            .as_ref()
            .and_then(|update| update.track.as_ref())
            .and_then(|track| track.artwork.clone());
        let next = state.view();
        island.update(scene, progress, artwork, next, true)?;
        if next != view {
            view = next;
            overlay.set_hit_area(hit_for(view))?;
            overlay.set_extended(view.extended())?;
        }
    }

    unsafe {
        let _ = KillTimer(None, timer);
    }
    drop(tray);
    drop(media);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_is_centered_below_the_top_margin() {
        for view in View::ALL {
            let (w, h) = view.size();
            let (x, y) = placement(view);
            assert_eq!(x * 2.0 + w, OVERLAY.0, "{}", view.name());
            assert_eq!(y, TOP);
            assert!(x >= 0.0 && y + h <= OVERLAY.1);
            let hit = hit_for(view);
            assert_eq!(
                (hit.x, hit.y, hit.w, hit.h, hit.radius),
                (x, y, w, h, view.radius())
            );
            let shape = shape_for(view, 1.5);
            assert_eq!(
                (
                    shape.rect.x,
                    shape.rect.y,
                    shape.rect.w,
                    shape.rect.h,
                    shape.radius
                ),
                (x * 1.5, y * 1.5, w * 1.5, h * 1.5, view.radius() * 1.5)
            );
            assert!(view_index(view) < 4);
        }
        let mut seen = [false; 4];
        for view in View::ALL {
            let i = view_index(view);
            assert!(!seen[i], "duplicate layer index for {}", view.name());
            seen[i] = true;
        }
    }

    fn time(hour: u16, minute: u16, day: u16, weekday: u16) -> SYSTEMTIME {
        SYSTEMTIME {
            wYear: 2026,
            wMonth: 12,
            wDayOfWeek: weekday,
            wDay: day,
            wHour: hour,
            wMinute: minute,
            wSecond: 0,
            wMilliseconds: 0,
        }
    }

    #[test]
    fn idle_scene_shows_clock_date_power_and_network() {
        let power = Power {
            percent: Some(82),
            charging: false,
        };
        let network = Network { online: true };
        let scene = build_scene(None, &time(9, 5, 31, 4), &power, &network);
        assert_eq!(scene.clock, "09:05");
        assert_eq!(scene.date, "Thursday, 31 December");
        assert_eq!(scene.power, "82%");
        assert!(scene.online);
        assert!(scene.title.is_empty());
        assert!(!scene.playing);
        assert_eq!(scene.artwork, None);
    }

    #[test]
    fn media_scene_carries_track_state_and_artwork_identity() {
        let artwork = Arc::new(Artwork::new(1, 1, vec![0x10, 0x20, 0x30, 0xff]).unwrap());
        let track = buddy_platform::Track {
            title: "  ".to_owned(),
            artist: "M83".to_owned(),
            album: String::new(),
            source: String::new(),
            playing: true,
            can_next: false,
            can_previous: true,
            can_seek: false,
            position_ms: 0,
            duration_ms: 0,
            artwork: Some(artwork.clone()),
        };
        let update = Update {
            track: Some(track),
            at: Instant::now(),
        };
        let scene = build_scene(
            Some(&update),
            &time(12, 0, 1, 0),
            &Power::default(),
            &Network { online: false },
        );
        assert_eq!(scene.title, "Unknown title");
        assert_eq!(scene.artist, "M83");
        assert!(scene.playing && scene.can_prev && !scene.can_next);
        assert_eq!(scene.artwork, Some(Arc::as_ptr(&artwork) as usize));
        assert_eq!(scene.power, "AC power");
        assert!(!scene.online);
    }
}
