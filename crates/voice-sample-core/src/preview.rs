//! A background player for extracted mono PCM16 WAV files and mono f32 buffers.

use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use thiserror::Error;

#[cfg_attr(windows, path = "preview/winmm.rs")]
#[cfg_attr(not(windows), path = "preview/rodio_output.rs")]
mod output;
use output::Session;

const MAX_PREVIEW_SECONDS: usize = 60;
const TICK: Duration = Duration::from_millis(25);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackState {
    #[default]
    Idle,
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PlaybackSnapshot {
    /// Advances with each load, including failed loads.
    pub clip_id: u64,
    pub state: PlaybackState,
    pub position_sec: f64,
    pub duration_sec: f64,
}

#[derive(Debug)]
pub enum PlaybackEvent {
    Loaded { clip_id: u64, duration_sec: f64 },
    Finished { clip_id: u64 },
    Error { clip_id: u64, error: PreviewError },
}

#[derive(Debug, Error)]
pub enum PreviewError {
    #[error("Không tạo được luồng nghe thử: {0}")]
    WorkerStart(#[source] io::Error),
    #[error("Hàng đợi nghe thử đang bận")]
    QueueFull,
    #[error("Luồng nghe thử đã dừng")]
    WorkerClosed,
    #[error("Chưa nạp đoạn âm thanh nghe thử")]
    NoClip,
    #[error("Vị trí tua phải là số giây hữu hạn và không âm")]
    InvalidPosition,
    #[error("Buffer cần là mono f32 hữu hạn, tối đa 60 giây, từ 8 000 đến 96 000 Hz")]
    InvalidPcm,
    #[error("Không đọc được WAV {path}: {source}")]
    WavIo {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("WAV nghe thử phải là mono PCM16, tối đa 60 giây, từ 8 000 đến 96 000 Hz")]
    InvalidWav,
    #[error("Không mở được thiết bị phát âm thanh: {0}")]
    AudioDevice(String),
    #[error("Thiết bị phát âm thanh gặp lỗi: {0}")]
    AudioStream(String),
}

/// Command methods enqueue work without waiting for file I/O or the audio device.
/// Poll `snapshot()` and drain `try_event()` from the consuming thread.
pub struct PreviewPlayer {
    commands: SyncSender<Command>,
    events: Mutex<Receiver<PlaybackEvent>>,
    snapshot: Arc<Mutex<PlaybackSnapshot>>,
    shutdown: Arc<AtomicBool>,
}

impl PreviewPlayer {
    pub fn new() -> Result<Self, PreviewError> {
        let (commands, inbox) = mpsc::sync_channel(32);
        let (outbox, events) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(PlaybackSnapshot::default()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_shutdown = Arc::clone(&shutdown);
        thread::Builder::new()
            .name("voice-preview".into())
            .spawn(move || run(inbox, outbox, worker_snapshot, worker_shutdown))
            .map_err(PreviewError::WorkerStart)?;
        Ok(Self {
            commands,
            events: Mutex::new(events),
            snapshot,
            shutdown,
        })
    }

    /// Stops the previous clip when this command reaches the worker.
    pub fn load_wav(&self, path: impl Into<PathBuf>) -> Result<(), PreviewError> {
        self.send(Command::LoadWav(path.into()))
    }

    /// Loads mono f32 PCM using shared ownership of the sample buffer.
    pub fn load_pcm(&self, sample_rate: u32, samples: Arc<[f32]>) -> Result<(), PreviewError> {
        self.send(Command::LoadPcm(Clip {
            sample_rate,
            samples,
        }))
    }

    /// Starts from zero for `None` or at the specified point for `Some`.
    pub fn play(&self, start_sec: Option<f64>) -> Result<(), PreviewError> {
        let start = start_sec.unwrap_or(0.0);
        validate_position(start)?;
        self.send(Command::Play(start))
    }

    pub fn pause(&self) -> Result<(), PreviewError> {
        self.send(Command::Pause)
    }
    pub fn resume(&self) -> Result<(), PreviewError> {
        self.send(Command::Resume)
    }
    pub fn stop(&self) -> Result<(), PreviewError> {
        self.send(Command::Stop)
    }

    /// Clamps positions past the end to the clip duration.
    pub fn seek(&self, position_sec: f64) -> Result<(), PreviewError> {
        validate_position(position_sec)?;
        self.send(Command::Seek(position_sec))
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        *self
            .snapshot
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub fn try_event(&self) -> Option<PlaybackEvent> {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .try_recv()
            .ok()
    }

    fn send(&self, command: Command) -> Result<(), PreviewError> {
        self.commands
            .try_send(command)
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => PreviewError::QueueFull,
                mpsc::TrySendError::Disconnected(_) => PreviewError::WorkerClosed,
            })
    }
}

impl Drop for PreviewPlayer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
    }
}

fn validate_position(position: f64) -> Result<(), PreviewError> {
    if position.is_finite() && position >= 0.0 {
        Ok(())
    } else {
        Err(PreviewError::InvalidPosition)
    }
}

enum Command {
    LoadWav(PathBuf),
    LoadPcm(Clip),
    Play(f64),
    Pause,
    Resume,
    Stop,
    Seek(f64),
}

struct Clip {
    sample_rate: u32,
    samples: Arc<[f32]>,
}

impl Clip {
    fn duration(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.sample_rate)
    }

    fn valid(&self) -> bool {
        valid_length(self.sample_rate, self.samples.len())
            && self
                .samples
                .iter()
                .all(|value| value.is_finite() && value.abs() <= 1.0)
    }
}

fn valid_length(sample_rate: u32, len: usize) -> bool {
    (8_000..=96_000).contains(&sample_rate)
        && (1..=sample_rate as usize * MAX_PREVIEW_SECONDS).contains(&len)
}

#[derive(Default)]
struct Worker {
    status: PlaybackSnapshot,
    clip: Option<Clip>,
    session: Option<Session>,
}

impl Worker {
    fn handle(&mut self, command: Command) -> Result<Option<PlaybackEvent>, PreviewError> {
        match command {
            Command::LoadWav(path) => self.load(|| read_wav(&path)),
            Command::LoadPcm(clip) => self.load(|| {
                if clip.valid() {
                    Ok(clip)
                } else {
                    Err(PreviewError::InvalidPcm)
                }
            }),
            Command::Play(position) => self.reposition(position, true),
            Command::Seek(position) => self.reposition(position, false),
            Command::Pause => {
                if let Some(session) = self
                    .session
                    .as_ref()
                    .filter(|_| self.status.state == PlaybackState::Playing)
                {
                    session.pause()?;
                    self.status.position_sec = session.position()?.min(self.status.duration_sec);
                    self.status.state = PlaybackState::Paused;
                }
                Ok(None)
            }
            Command::Resume => {
                if self.status.state == PlaybackState::Paused {
                    if let Some(session) = &self.session {
                        session.resume()?;
                        self.status.state = PlaybackState::Playing;
                    }
                }
                Ok(None)
            }
            Command::Stop => {
                self.session = None;
                self.status.position_sec = 0.0;
                if self.clip.is_some() {
                    self.status.state = PlaybackState::Stopped;
                }
                Ok(None)
            }
        }
    }

    fn load(
        &mut self,
        load: impl FnOnce() -> Result<Clip, PreviewError>,
    ) -> Result<Option<PlaybackEvent>, PreviewError> {
        self.session = None;
        self.clip = None;
        self.status = PlaybackSnapshot {
            clip_id: self.status.clip_id.wrapping_add(1),
            ..PlaybackSnapshot::default()
        };
        let clip = load()?;
        self.status.state = PlaybackState::Stopped;
        self.status.duration_sec = clip.duration();
        self.clip = Some(clip);
        Ok(Some(PlaybackEvent::Loaded {
            clip_id: self.status.clip_id,
            duration_sec: self.status.duration_sec,
        }))
    }

    fn reposition(
        &mut self,
        position: f64,
        play: bool,
    ) -> Result<Option<PlaybackEvent>, PreviewError> {
        let clip = self.clip.as_ref().ok_or(PreviewError::NoClip)?;
        let offset = (position * f64::from(clip.sample_rate)).round() as usize;
        let offset = offset.min(clip.samples.len());
        if !play && self.status.state == PlaybackState::Stopped {
            self.status.position_sec = offset as f64 / f64::from(clip.sample_rate);
            return Ok(None);
        }
        if offset == clip.samples.len() {
            let emit_finished = play || self.status.state == PlaybackState::Playing;
            self.session = None;
            self.status.state = PlaybackState::Stopped;
            self.status.position_sec = self.status.duration_sec;
            return Ok(emit_finished.then_some(PlaybackEvent::Finished {
                clip_id: self.status.clip_id,
            }));
        }
        let positioned = match &mut self.session {
            Some(session) => session.seek(
                clip,
                offset,
                !play && self.status.state == PlaybackState::Paused,
            ),
            None if play => Session::open(clip, offset).map(|session| {
                self.session = Some(session);
            }),
            None => Ok(()),
        };
        if let Err(error) = positioned {
            self.session = None;
            self.status.state = PlaybackState::Stopped;
            return Err(error);
        }
        self.status.position_sec = offset as f64 / f64::from(clip.sample_rate);
        if play {
            self.status.state = PlaybackState::Playing;
        }
        Ok(None)
    }

    fn update(&mut self) -> Option<PlaybackEvent> {
        match self.session.as_mut()?.progress() {
            Err(error) => {
                self.session = None;
                self.status.state = PlaybackState::Stopped;
                Some(PlaybackEvent::Error {
                    clip_id: self.status.clip_id,
                    error,
                })
            }
            Ok(None) if self.status.state == PlaybackState::Playing => {
                self.status.position_sec = self.status.duration_sec;
                self.status.state = PlaybackState::Stopped;
                Some(PlaybackEvent::Finished {
                    clip_id: self.status.clip_id,
                })
            }
            Ok(Some(position)) if self.status.state == PlaybackState::Playing => {
                self.status.position_sec = position.min(self.status.duration_sec);
                None
            }
            _ => None,
        }
    }
}

fn run(
    commands: Receiver<Command>,
    events: mpsc::Sender<PlaybackEvent>,
    snapshot: Arc<Mutex<PlaybackSnapshot>>,
    shutdown: Arc<AtomicBool>,
) {
    let mut worker = Worker::default();
    while !shutdown.load(Ordering::Acquire) {
        let received = commands.recv_timeout(TICK);
        if shutdown.load(Ordering::Acquire) {
            break;
        }
        let event = match received {
            Ok(command) => match worker.handle(command) {
                Ok(event) => event,
                Err(error) => Some(PlaybackEvent::Error {
                    clip_id: worker.status.clip_id,
                    error,
                }),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let progress = worker.update();
        *snapshot.lock().unwrap_or_else(|error| error.into_inner()) = worker.status;
        for event in [event, progress].into_iter().flatten() {
            if events.send(event).is_err() {
                return;
            }
        }
    }
}

fn read_wav(path: &Path) -> Result<Clip, PreviewError> {
    let io_error = |source| PreviewError::WavIo {
        path: path.to_path_buf(),
        source,
    };
    let file = File::open(path).map_err(io_error)?;
    let metadata = file.metadata().map_err(io_error)?;
    if !metadata.is_file() {
        return Err(PreviewError::InvalidWav);
    }
    let mut file = BufReader::new(file);
    let mut header = [0; 12];
    file.read_exact(&mut header).map_err(io_error)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Err(PreviewError::InvalidWav);
    }
    let end = 8 + u64::from(le_u32(&header[4..]));
    if end > metadata.len() {
        return Err(PreviewError::InvalidWav);
    }
    let mut sample_rate = None;
    let mut cursor = 12;
    while cursor + 8 <= end {
        let mut chunk = [0; 8];
        file.read_exact(&mut chunk).map_err(io_error)?;
        let size = u64::from(le_u32(&chunk[4..]));
        let next = cursor + 8 + size + size % 2;
        if next > end {
            return Err(PreviewError::InvalidWav);
        }
        if &chunk[..4] == b"fmt " && size >= 16 {
            let mut fmt = [0; 16];
            file.read_exact(&mut fmt).map_err(io_error)?;
            if [
                fmt[0], fmt[1], fmt[2], fmt[3], fmt[12], fmt[13], fmt[14], fmt[15],
            ] != [1, 0, 1, 0, 2, 0, 16, 0]
            {
                return Err(PreviewError::InvalidWav);
            }
            sample_rate = Some(le_u32(&fmt[4..]));
        } else if &chunk[..4] == b"data" {
            let sample_rate = sample_rate.ok_or(PreviewError::InvalidWav)?;
            if size % 2 != 0 || !valid_length(sample_rate, (size / 2) as usize) {
                return Err(PreviewError::InvalidWav);
            }
            let mut bytes = vec![0; size as usize];
            file.read_exact(&mut bytes).map_err(io_error)?;
            let samples = bytes
                .chunks_exact(2)
                .map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32_768.0)
                .collect();
            return Ok(Clip {
                sample_rate,
                samples,
            });
        }
        file.seek(SeekFrom::Start(next)).map_err(io_error)?;
        cursor = next;
    }
    Err(PreviewError::InvalidWav)
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}
