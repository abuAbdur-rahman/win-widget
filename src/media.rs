use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use windows::Graphics::Imaging::*;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

fn wait_for<T>(
    ready: impl Fn() -> windows::core::Result<bool>,
    cancel: impl FnOnce() -> windows::core::Result<()>,
    result: impl FnOnce() -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    let deadline = Instant::now() + Duration::from_millis(750);
    loop {
        if ready()? {
            return result();
        }
        if Instant::now() >= deadline {
            let _ = cancel();
            return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                0x800705B4_u32 as i32,
            )));
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

macro_rules! wait {
    ($operation:expr) => {{
        let operation = $operation;
        wait_for(
            || operation.Status().map(|status| status.0 != 0),
            || operation.Cancel(),
            || operation.GetResults(),
        )
    }};
}

pub const INDEX: usize = 3;
pub const ART_SIZE: u32 = 64;

#[derive(Clone, Copy)]
pub enum Action {
    Previous,
    Toggle,
    Next,
}

impl Action {
    pub const ALL: [Self; 3] = [Self::Previous, Self::Toggle, Self::Next];
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Track {
    generation: u64,
    pub title: String,
    pub artist: String,
    pub art: Option<Vec<u8>>,
    pub playing: bool,
    pub enabled: [bool; 3],
}

#[derive(Clone, Copy)]
struct Command {
    action: Action,
    generation: u64,
}

struct Client {
    commands: SyncSender<Command>,
    updates: Receiver<Track>,
    current: Track,
}

thread_local! {
    static CLIENT: RefCell<Option<Client>> = const { RefCell::new(None) };
    /// Keeps the latest click while the worker is busy reading a track, so a
    /// full command channel does not silently drop input.
    static PENDING: RefCell<Option<Command>> = const { RefCell::new(None) };
}

pub fn set_visible(visible: bool) {
    if !visible {
        CLIENT.replace(None);
        PENDING.replace(None);
    } else if CLIENT.with(|slot| slot.borrow().is_none()) {
        start();
    }
}

fn start() {
    let (commands, command_rx) = mpsc::sync_channel(8);
    let (update_tx, updates) = mpsc::channel();
    if std::thread::Builder::new()
        .name("DeskTiles media".into())
        .spawn(move || worker(command_rx, update_tx))
        .is_ok()
    {
        CLIENT.replace(Some(Client {
            commands,
            updates,
            current: Track::default(),
        }));
    }
}

pub fn with_track<T>(read: impl FnOnce(&Track) -> T) -> T {
    CLIENT.with(|client| match client.borrow().as_ref() {
        Some(client) => read(&client.current),
        None => read(&Track::default()),
    })
}

pub fn poll() -> bool {
    CLIENT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(client) = slot.as_mut() else {
            return false;
        };
        if let Some(command) = PENDING.take() {
            match client.commands.try_send(command) {
                Ok(()) => {}
                Err(TrySendError::Full(command)) => PENDING.set(Some(command)),
                Err(TrySendError::Disconnected(_)) => {}
            };
        }
        let Some(next) = client.updates.try_iter().last() else {
            return false;
        };
        client.current = next;
        true
    })
}

pub fn send(action: Action) {
    CLIENT.with(|slot| {
        if let Some(client) = slot.borrow().as_ref() {
            let command = Command {
                action,
                generation: client.current.generation,
            };
            if let Err(TrySendError::Full(command)) = client.commands.try_send(command) {
                PENDING.set(Some(command));
            }
        }
    });
}

fn worker(commands: Receiver<Command>, updates: Sender<Track>) {
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok() {
        run_session_loop(commands, updates);
        unsafe { RoUninitialize() };
    }
}

fn run_session_loop(commands: Receiver<Command>, updates: Sender<Track>) {
    let mut manager = None;
    let mut previous = Track::default();
    let mut previous_session = None;
    let mut generation = 0_u64;
    let mut artwork_retry = Instant::now();
    loop {
        if manager.is_none() {
            manager = Manager::RequestAsync()
                .and_then(|request| wait!(request))
                .ok();
        }
        let session = manager
            .as_ref()
            .and_then(|value| value.GetCurrentSession().ok());
        if session != previous_session {
            generation = generation.wrapping_add(1);
            previous_session.clone_from(&session);
        }
        let track = session
            .as_ref()
            .map(|session| read_track(session, generation, &previous, &mut artwork_retry))
            .unwrap_or_default();
        if track != previous {
            if updates.send(track.clone()).is_err() {
                return;
            }
            previous = track;
        }

        match commands.recv_timeout(Duration::from_secs(1)) {
            Ok(command) => {
                let current = manager
                    .as_ref()
                    .and_then(|value| value.GetCurrentSession().ok());
                if let Some(session) = current.as_ref()
                    && command.generation == generation
                    && current == previous_session
                {
                    let result = match command.action {
                        Action::Previous => session.TrySkipPreviousAsync(),
                        Action::Toggle => {
                            let controls =
                                session.GetPlaybackInfo().and_then(|info| info.Controls());
                            if controls.is_ok_and(|value| {
                                value.IsPlayPauseToggleEnabled().unwrap_or(false)
                            }) {
                                session.TryTogglePlayPauseAsync()
                            } else if session
                                .GetPlaybackInfo()
                                .and_then(|info| info.PlaybackStatus())
                                .is_ok_and(|status| status == Playback::Playing)
                            {
                                session.TryPauseAsync()
                            } else {
                                session.TryPlayAsync()
                            }
                        }
                        Action::Next => session.TrySkipNextAsync(),
                    };
                    let _ = result.and_then(|operation| wait!(operation));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn read_track(
    session: &Session,
    generation: u64,
    previous: &Track,
    artwork_retry: &mut Instant,
) -> Track {
    let properties = session
        .TryGetMediaPropertiesAsync()
        .and_then(|request| wait!(request))
        .ok();
    let mut track = Track {
        generation,
        ..Track::default()
    };
    if let Some(properties) = properties {
        track.title = properties
            .Title()
            .map(|value| value.to_string())
            .unwrap_or_default();
        track.artist = properties
            .Artist()
            .map(|value| value.to_string())
            .unwrap_or_default();
        let same_track = generation == previous.generation
            && track.title == previous.title
            && track.artist == previous.artist;
        let now = Instant::now();
        track.art = if same_track && (previous.art.is_some() || now < *artwork_retry) {
            previous.art.clone()
        } else {
            *artwork_retry = now + Duration::from_secs(5);
            artwork(&properties).ok().flatten()
        };
    }
    if let Ok(info) = session.GetPlaybackInfo() {
        track.playing = info
            .PlaybackStatus()
            .is_ok_and(|status| status == Playback::Playing);
        if let Ok(controls) = info.Controls() {
            track.enabled = [
                controls.IsPreviousEnabled().unwrap_or(false),
                controls.IsPlayPauseToggleEnabled().unwrap_or(false)
                    || if track.playing {
                        controls.IsPauseEnabled().unwrap_or(false)
                    } else {
                        controls.IsPlayEnabled().unwrap_or(false)
                    },
                controls.IsNextEnabled().unwrap_or(false),
            ];
        }
    }
    track
}

fn artwork(properties: &Properties) -> windows::core::Result<Option<Vec<u8>>> {
    let stream = wait!(properties.Thumbnail()?.OpenReadAsync()?)?;
    if stream.Size()? > 8 * 1024 * 1024 {
        return Ok(None);
    }
    let decoder = wait!(BitmapDecoder::CreateAsync(&stream)?)?;
    if u64::from(decoder.PixelWidth()?) * u64::from(decoder.PixelHeight()?) > 16_000_000 {
        return Ok(None);
    }
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(ART_SIZE)?;
    transform.SetScaledHeight(ART_SIZE)?;
    let bytes = wait!(decoder.GetPixelDataTransformedAsync(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Ignore,
        &transform,
        ExifOrientationMode::IgnoreExifOrientation,
        ColorManagementMode::DoNotColorManage,
    )?)?
    .DetachPixelData()?;
    Ok(
        (bytes.as_slice().len() == (ART_SIZE * ART_SIZE * 4) as usize)
            .then(|| bytes.as_slice().to_vec()),
    )
}
