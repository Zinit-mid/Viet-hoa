#![cfg(feature = "preview")]

use std::{
    error::Error,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use voice_sample_core::preview::{PlaybackEvent, PlaybackState, PreviewError, PreviewPlayer};

fn next_event(player: &PreviewPlayer) -> Result<PlaybackEvent, Box<dyn Error>> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Some(event) = player.try_event() {
            return Ok(event);
        }
        thread::sleep(Duration::from_millis(5));
    }
    Err("preview event timed out".into())
}

#[test]
fn loads_replaces_and_reports_errors_on_worker() -> Result<(), Box<dyn Error>> {
    let player = PreviewPlayer::new()?;
    assert_eq!(player.snapshot().state, PlaybackState::Idle);
    player.load_pcm(24_000, Arc::from(vec![0.0; 12_000]))?;
    assert!(matches!(
        next_event(&player)?,
        PlaybackEvent::Loaded {
            clip_id: 1,
            duration_sec: 0.5
        }
    ));
    player.play(Some(3.0))?;
    assert!(matches!(
        next_event(&player)?,
        PlaybackEvent::Finished { clip_id: 1 }
    ));
    assert_eq!(player.snapshot().position_sec, 0.5);
    player.load_pcm(24_000, Arc::from([f32::NAN]))?;
    assert!(matches!(
        next_event(&player)?,
        PlaybackEvent::Error {
            clip_id: 2,
            error: PreviewError::InvalidPcm
        }
    ));
    assert_eq!(player.snapshot().state, PlaybackState::Idle);
    let dir = tempfile::tempdir()?;
    player.load_wav(dir.path().join("missing.wav"))?;
    assert!(matches!(
        next_event(&player)?,
        PlaybackEvent::Error {
            clip_id: 3,
            error: PreviewError::WavIo { .. }
        }
    ));
    Ok(())
}
