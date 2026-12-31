//! The current media session, its transport controls and its cover art.
//!
//! Windows exposes media through SMTC. [`Media::start`] runs a worker thread that owns a
//! `GlobalSystemMediaTransportControlsSessionManager`, follows the current session and turns
//! its events into a stream of [`Update`]s. The UI thread polls them and sends [`Command`]s
//! back; no WinRT call ever blocks the UI thread.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    MediaPropertiesChangedEventArgs, PlaybackInfoChangedEventArgs, SessionsChangedEventArgs,
    TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

/// How long the worker waits without events before refreshing the playback timeline.
const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Longest edge of decoded cover art, in pixels. Artwork is drawn at 56 logical pixels.
const ARTWORK_MAX: u32 = 256;

/// Cover art as premultiplied BGRA8 pixels, ready for the painter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artwork {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl Artwork {
    /// Builds artwork from premultiplied BGRA8 pixels, rejecting a mismatched length.
    pub fn new(width: u32, height: u32, bgra: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0 || height == 0 || bgra.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            bgra,
        })
    }

    /// Straight-alpha RGBA pixels for palette extraction.
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bgra.len());
        for pixel in self.bgra.chunks_exact(4) {
            let alpha = pixel[3] as u32;
            let straight = |channel: u8| -> u8 {
                if alpha == 0 {
                    0
                } else if alpha == 255 {
                    channel
                } else {
                    ((channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8
                }
            };
            out.extend_from_slice(&[
                straight(pixel[2]),
                straight(pixel[1]),
                straight(pixel[0]),
                pixel[3],
            ]);
        }
        out
    }
}

/// What Windows currently knows about the track.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// App User Model ID of the player that owns the session.
    pub source: String,
    pub playing: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_seek: bool,
    /// Playback position when the snapshot was taken, in milliseconds.
    pub position_ms: u64,
    /// Track length in milliseconds, or zero when the session does not report one.
    pub duration_ms: u64,
    pub artwork: Option<Arc<Artwork>>,
}

/// A snapshot of the media session and when it was taken.
#[derive(Clone, Debug)]
pub struct Update {
    /// The current track, or `None` when no session is present.
    pub track: Option<Track>,
    /// When the snapshot was taken.
    pub at: Instant,
}

impl Update {
    /// Playback position in milliseconds, advanced locally while the track is playing.
    pub fn position_ms(&self, now: Instant) -> u64 {
        match &self.track {
            Some(track) => advance(
                track.position_ms,
                track.duration_ms,
                now.saturating_duration_since(self.at),
                track.playing,
            ),
            None => 0,
        }
    }
}

/// A transport action sent to the current media session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    /// Move the playback position, in milliseconds from the start of the track.
    Seek(u64),
}

/// Handle to the media worker. Dropping it stops the worker.
pub struct Media {
    requests: Sender<Request>,
    updates: Receiver<Update>,
}

impl Media {
    /// Starts the worker and waits until it has acquired the SMTC session manager.
    pub fn start() -> Result<Self> {
        let (requests_tx, requests_rx) = mpsc::channel::<Request>();
        let (updates_tx, updates_rx) = mpsc::channel::<Update>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        let worker_requests = requests_tx.clone();

        thread::Builder::new()
            .name("buddy-media".into())
            .spawn(move || worker(requests_rx, worker_requests, updates_tx, ready_tx))
            .map_err(|error| {
                Error::new(E_FAIL, format!("could not start the media worker: {error}"))
            })?;

        match ready_rx.recv() {
            Ok(result) => result?,
            Err(_) => {
                return Err(Error::new(
                    E_FAIL,
                    "the media worker stopped before it was ready",
                ))
            }
        }

        Ok(Self {
            requests: requests_tx,
            updates: updates_rx,
        })
    }

    /// Returns the next update, if any. Never blocks.
    pub fn poll(&self) -> Option<Update> {
        self.updates.try_recv().ok()
    }

    /// Queues a transport command. Returns `false` when the worker has stopped.
    pub fn send(&self, command: Command) -> bool {
        self.requests.send(Request::Command(command)).is_ok()
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.requests.send(Request::Shutdown);
    }
}

enum Request {
    Refresh { media: bool },
    Command(Command),
    Shutdown,
}

/// Initializes the WinRT runtime for the worker thread and shuts it down on drop.
struct RoGuard;

impl RoGuard {
    fn new() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}

impl Drop for RoGuard {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

struct SessionTokens {
    media: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

struct MediaDetails {
    title: String,
    artist: String,
    album: String,
    artwork: Option<Arc<Artwork>>,
}

struct SessionBinding {
    session: Session,
    tokens: SessionTokens,
    details: Option<MediaDetails>,
    dirty_media: bool,
}

impl SessionBinding {
    fn new(session: Session, requests: &Sender<Request>) -> Self {
        let media = {
            let requests = requests.clone();
            TypedEventHandler::<Session, MediaPropertiesChangedEventArgs>::new(move |_, _| {
                let _ = requests.send(Request::Refresh { media: true });
                Ok(())
            })
        };
        let playback = {
            let requests = requests.clone();
            TypedEventHandler::<Session, PlaybackInfoChangedEventArgs>::new(move |_, _| {
                let _ = requests.send(Request::Refresh { media: false });
                Ok(())
            })
        };
        let timeline = {
            let requests = requests.clone();
            TypedEventHandler::<Session, TimelinePropertiesChangedEventArgs>::new(move |_, _| {
                let _ = requests.send(Request::Refresh { media: false });
                Ok(())
            })
        };
        let tokens = SessionTokens {
            media: session.MediaPropertiesChanged(&media).ok(),
            playback: session.PlaybackInfoChanged(&playback).ok(),
            timeline: session.TimelinePropertiesChanged(&timeline).ok(),
        };
        Self {
            session,
            tokens,
            details: None,
            dirty_media: true,
        }
    }

    fn detach(&self) {
        if let Some(token) = self.tokens.media {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.tokens.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.tokens.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

fn worker(
    inbox: Receiver<Request>,
    requests: Sender<Request>,
    updates: Sender<Update>,
    ready: Sender<Result<()>>,
) {
    match Worker::new(inbox, requests, updates) {
        Ok(mut worker) => {
            let _ = ready.send(Ok(()));
            worker.run();
        }
        Err(error) => {
            let _ = ready.send(Err(error));
        }
    }
}

struct Worker {
    manager: SessionManager,
    manager_events: (i64, i64),
    binding: Option<SessionBinding>,
    last: Option<Track>,
    inbox: Receiver<Request>,
    requests: Sender<Request>,
    updates: Sender<Update>,
    // Declared last so WinRT objects are released before the runtime is uninitialized.
    _ro: RoGuard,
}

impl Worker {
    fn new(
        inbox: Receiver<Request>,
        requests: Sender<Request>,
        updates: Sender<Update>,
    ) -> Result<Self> {
        let ro = RoGuard::new()?;
        let manager = SessionManager::RequestAsync().and_then(|operation| operation.join())?;

        let current = {
            let requests = requests.clone();
            TypedEventHandler::<SessionManager, CurrentSessionChangedEventArgs>::new(move |_, _| {
                let _ = requests.send(Request::Refresh { media: true });
                Ok(())
            })
        };
        let sessions = {
            let requests = requests.clone();
            TypedEventHandler::<SessionManager, SessionsChangedEventArgs>::new(move |_, _| {
                let _ = requests.send(Request::Refresh { media: true });
                Ok(())
            })
        };
        let current_token = manager.CurrentSessionChanged(&current)?;
        let sessions_token = match manager.SessionsChanged(&sessions) {
            Ok(token) => token,
            Err(error) => {
                let _ = manager.RemoveCurrentSessionChanged(current_token);
                return Err(error);
            }
        };

        Ok(Self {
            manager,
            manager_events: (current_token, sessions_token),
            binding: None,
            last: None,
            inbox,
            requests,
            updates,
            _ro: ro,
        })
    }

    fn run(&mut self) {
        self.refresh(true);
        loop {
            let request = match self.inbox.recv_timeout(POLL_INTERVAL) {
                Ok(request) => request,
                Err(RecvTimeoutError::Timeout) => Request::Refresh { media: false },
                Err(RecvTimeoutError::Disconnected) => break,
            };
            match request {
                Request::Shutdown => break,
                Request::Refresh { media } => self.refresh(media),
                Request::Command(command) => {
                    self.command(command);
                    self.refresh(false);
                }
            }
        }
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if let Some(binding) = self.binding.take() {
            binding.detach();
        }
        let _ = self
            .manager
            .RemoveCurrentSessionChanged(self.manager_events.0);
        let _ = self.manager.RemoveSessionsChanged(self.manager_events.1);
    }

    fn clear(&mut self) {
        if let Some(binding) = self.binding.take() {
            binding.detach();
        }
        self.publish(None);
    }

    fn publish(&mut self, track: Option<Track>) {
        if track != self.last {
            self.last = track.clone();
            let _ = self.updates.send(Update {
                track,
                at: Instant::now(),
            });
        }
    }

    /// Reads the current session and publishes a track snapshot if anything changed.
    /// `media_changed` forces the title, artist and artwork to be read again.
    fn refresh(&mut self, media_changed: bool) {
        let session = match self.manager.GetCurrentSession() {
            Ok(session) => session,
            Err(_) => {
                self.clear();
                return;
            }
        };

        let same = self
            .binding
            .as_ref()
            .is_some_and(|binding| same_session(&binding.session, &session));
        if !same {
            if let Some(old) = self.binding.take() {
                old.detach();
            }
            self.binding = Some(SessionBinding::new(session, &self.requests));
        }
        let Some(binding) = self.binding.as_mut() else {
            return;
        };

        if media_changed || binding.dirty_media {
            match read_media(&binding.session) {
                Ok(details) => {
                    binding.details = Some(details);
                    binding.dirty_media = false;
                }
                Err(_) => binding.dirty_media = true,
            }
        }

        let source = binding
            .session
            .SourceAppUserModelId()
            .map(|id| id.to_string_lossy())
            .unwrap_or_default();
        let track = read_track(binding, source);
        self.publish(Some(track));
    }

    fn command(&mut self, command: Command) {
        let Some(binding) = self.binding.as_ref() else {
            return;
        };
        let session = &binding.session;
        match command {
            Command::Play => {
                let _ = session
                    .TryPlayAsync()
                    .and_then(|operation| operation.join());
            }
            Command::Pause => {
                let _ = session
                    .TryPauseAsync()
                    .and_then(|operation| operation.join());
            }
            Command::Toggle => {
                let _ = session
                    .TryTogglePlayPauseAsync()
                    .and_then(|operation| operation.join());
            }
            Command::Next => {
                let _ = session
                    .TrySkipNextAsync()
                    .and_then(|operation| operation.join());
            }
            Command::Previous => {
                let _ = session
                    .TrySkipPreviousAsync()
                    .and_then(|operation| operation.join());
            }
            Command::Seek(milliseconds) => {
                let _ = session
                    .TryChangePlaybackPositionAsync(seek_ticks(milliseconds))
                    .and_then(|operation| operation.join());
            }
        }
    }
}

fn same_session(a: &Session, b: &Session) -> bool {
    Interface::as_raw(a) == Interface::as_raw(b)
}

fn read_media(session: &Session) -> Result<MediaDetails> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let title = text(properties.Title());
    let artist = {
        let artist = text(properties.Artist());
        if artist.trim().is_empty() {
            text(properties.AlbumArtist())
        } else {
            artist
        }
    };
    let album = text(properties.AlbumTitle());
    let artwork = match properties.Thumbnail() {
        Ok(thumbnail) => decode_artwork(&thumbnail).ok().flatten().map(Arc::new),
        Err(_) => None,
    };
    Ok(MediaDetails {
        title,
        artist,
        album,
        artwork,
    })
}

fn text(value: Result<HSTRING>) -> String {
    value.map(|text| text.to_string_lossy()).unwrap_or_default()
}

fn read_track(binding: &SessionBinding, source: String) -> Track {
    let session = &binding.session;
    let playback = session.GetPlaybackInfo().ok();
    let playing = playback
        .as_ref()
        .and_then(|info| info.PlaybackStatus().ok())
        .is_some_and(|status| status == PlaybackStatus::Playing);
    let controls = playback.as_ref().and_then(|info| info.Controls().ok());
    let can_next = controls
        .as_ref()
        .is_some_and(|controls| controls.IsNextEnabled().unwrap_or(false));
    let can_previous = controls
        .as_ref()
        .is_some_and(|controls| controls.IsPreviousEnabled().unwrap_or(false));
    let can_seek = controls
        .as_ref()
        .is_some_and(|controls| controls.IsPlaybackPositionEnabled().unwrap_or(false));

    let (position_ms, duration_ms) = session
        .GetTimelineProperties()
        .map(|timeline| {
            let ticks = |value: Result<windows::Foundation::TimeSpan>| {
                value.map(|span| span.Duration).unwrap_or(0)
            };
            timeline_ms(
                ticks(timeline.Position()),
                ticks(timeline.StartTime()),
                ticks(timeline.EndTime()),
            )
        })
        .unwrap_or((0, 0));

    let details = binding.details.as_ref();
    Track {
        title: details
            .map(|details| details.title.clone())
            .unwrap_or_default(),
        artist: details
            .map(|details| details.artist.clone())
            .unwrap_or_default(),
        album: details
            .map(|details| details.album.clone())
            .unwrap_or_default(),
        source,
        playing,
        can_next,
        can_previous,
        can_seek,
        position_ms,
        duration_ms,
        artwork: details.and_then(|details| details.artwork.clone()),
    }
}

fn decode_artwork(reference: &IRandomAccessStreamReference) -> Result<Option<Artwork>> {
    let stream = reference.OpenReadAsync()?.join()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let width = decoder.OrientedPixelWidth()?;
    let height = decoder.OrientedPixelHeight()?;
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let (target_width, target_height) = fit(width, height, ARTWORK_MAX);
    let transform = if (target_width, target_height) != (width, height) {
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(target_width)?;
        transform.SetScaledHeight(target_height)?;
        Some(transform)
    } else {
        None
    };
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            transform.as_ref(),
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?;
    Ok(Artwork::new(
        target_width,
        target_height,
        pixels.as_slice().to_vec(),
    ))
}

/// Scales a width and height down to fit inside `max` on the longest edge, keeping proportions.
fn fit(width: u32, height: u32, max: u32) -> (u32, u32) {
    if width <= max && height <= max {
        return (width, height);
    }
    let longest = width.max(height) as f64;
    let scale = max as f64 / longest;
    let scaled_width = ((width as f64 * scale).round() as u32).max(1);
    let scaled_height = ((height as f64 * scale).round() as u32).max(1);
    (scaled_width, scaled_height)
}

/// Converts SMTC timeline ticks (100 ns) to `(position, duration)` in milliseconds.
/// `position` is relative to `start` and clamped to the reported range.
fn timeline_ms(position: i64, start: i64, end: i64) -> (u64, u64) {
    let span = end.saturating_sub(start);
    if span <= 0 {
        return (0, 0);
    }
    let duration = (span / 10_000) as u64;
    let offset = position.saturating_sub(start);
    let position = (offset / 10_000).clamp(0, duration as i64) as u64;
    (position, duration)
}

/// Converts a seek target in milliseconds to SMTC ticks (100 ns).
fn seek_ticks(milliseconds: u64) -> i64 {
    milliseconds.saturating_mul(10_000).min(i64::MAX as u64) as i64
}

/// Advances a snapshot's playback position by `elapsed` while the track is playing.
fn advance(position_ms: u64, duration_ms: u64, elapsed: Duration, playing: bool) -> u64 {
    let clamp = |position: u64| {
        if duration_ms > 0 {
            position.min(duration_ms)
        } else {
            position
        }
    };
    let position = clamp(position_ms);
    if !playing {
        return position;
    }
    let elapsed = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    clamp(position.saturating_add(elapsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(position_ms: u64, duration_ms: u64, playing: bool) -> Track {
        Track {
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            source: "Spotify.exe".into(),
            playing,
            can_next: true,
            can_previous: true,
            can_seek: true,
            position_ms,
            duration_ms,
            artwork: None,
        }
    }

    #[test]
    fn timeline_is_relative_to_start_and_clamped() {
        assert_eq!(timeline_ms(30_000_000, 0, 180_000_000), (3_000, 18_000));
        assert_eq!(timeline_ms(5_000_000, 2_000_000, 12_000_000), (300, 1_000));
        assert_eq!(timeline_ms(-5_000_000, 0, 10_000_000), (0, 1_000));
        assert_eq!(timeline_ms(20_000_000, 0, 10_000_000), (1_000, 1_000));
        assert_eq!(timeline_ms(1_000_000, 0, 0), (0, 0));
        assert_eq!(timeline_ms(1_000_000, 5_000_000, 2_000_000), (0, 0));
    }

    #[test]
    fn seek_targets_are_expressed_in_ticks() {
        assert_eq!(seek_ticks(0), 0);
        assert_eq!(seek_ticks(1_234), 12_340_000);
        assert_eq!(seek_ticks(u64::MAX), i64::MAX);
    }

    #[test]
    fn position_advances_only_while_playing() {
        let elapsed = Duration::from_millis(1_500);
        assert_eq!(advance(10_000, 60_000, elapsed, true), 11_500);
        assert_eq!(advance(10_000, 60_000, elapsed, false), 10_000);
        assert_eq!(advance(59_500, 60_000, elapsed, true), 60_000);
        assert_eq!(advance(10_000, 0, elapsed, true), 11_500);
    }

    #[test]
    fn update_position_uses_the_snapshot_age() {
        let at = Instant::now();
        let update = Update {
            track: Some(track(1_000, 5_000, true)),
            at,
        };
        assert_eq!(update.position_ms(at + Duration::from_millis(2_000)), 3_000);
        assert_eq!(update.position_ms(at + Duration::from_millis(9_000)), 5_000);

        let paused = Update {
            track: Some(track(1_000, 5_000, false)),
            at,
        };
        assert_eq!(paused.position_ms(at + Duration::from_millis(2_000)), 1_000);

        let absent = Update { track: None, at };
        assert_eq!(absent.position_ms(at), 0);
    }

    #[test]
    fn artwork_scales_down_to_fit() {
        assert_eq!(fit(100, 80, 256), (100, 80));
        assert_eq!(fit(512, 512, 256), (256, 256));
        assert_eq!(fit(1024, 512, 256), (256, 128));
        assert_eq!(fit(300, 1000, 256), (77, 256));
        assert_eq!(fit(0, 0, 256), (0, 0));
    }

    #[test]
    fn artwork_rejects_a_wrong_pixel_count() {
        assert!(Artwork::new(0, 1, Vec::new()).is_none());
        assert!(Artwork::new(1, 1, vec![0; 3]).is_none());
        assert!(Artwork::new(1, 1, vec![0; 4]).is_some());
        assert!(Artwork::new(u32::MAX, u32::MAX, Vec::new()).is_none());
    }

    #[test]
    fn artwork_rgba_unpremultiplies_the_cover() {
        // Premultiplied BGRA: one opaque blue pixel, one half-transparent red pixel.
        let artwork = Artwork::new(2, 1, vec![255, 0, 0, 255, 0, 0, 128, 128]).unwrap();
        assert_eq!(artwork.rgba(), vec![0, 0, 255, 255, 255, 0, 0, 128]);

        let clear = Artwork::new(1, 1, vec![10, 20, 30, 0]).unwrap();
        assert_eq!(clear.rgba(), vec![0, 0, 0, 0]);
    }
}
