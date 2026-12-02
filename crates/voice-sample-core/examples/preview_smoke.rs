//! Test Rodio playback and controls against the default output device.

use std::{
    error::Error,
    f32::consts::TAU,
    io,
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use voice_sample_core::preview::{
    PlaybackEvent, PlaybackSnapshot, PlaybackState, PreviewError, PreviewPlayer,
};

const RATE: u32 = 24_000;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Lỗi: {error}");
            if matches!(
                error.downcast_ref::<PreviewError>(),
                Some(PreviewError::AudioDevice(_))
            ) {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().map(PathBuf::from);
    if args.next().is_some() {
        return Err("Cách dùng: preview_smoke [mau.wav]".into());
    }
    let player = PreviewPlayer::new()?;
    if let Some(path) = path {
        player.load_wav(path)?;
    } else {
        player.load_pcm(RATE, test_signal())?;
    }
    let loaded = wait_for(&player, "nạp mẫu", |state, event| {
        matches!(event, Some(PlaybackEvent::Loaded { .. })).then_some(state)
    })?;
    if loaded.duration_sec < 1.5 {
        return Err("Mẫu kiểm thử điều khiển cần dài ít nhất 1,5 giây".into());
    }

    player.play(Some(0.1))?;
    wait_for(&player, "phát và cập nhật vị trí", |state, _| {
        (state.state == PlaybackState::Playing && state.position_sec >= 0.25).then_some(())
    })?;

    player.pause()?;
    let paused = wait_for(&player, "tạm dừng", |state, _| {
        (state.state == PlaybackState::Paused).then_some(state.position_sec)
    })?;
    thread::sleep(Duration::from_millis(150));
    if (player.snapshot().position_sec - paused).abs() > 0.001 {
        return Err("Vị trí vẫn thay đổi khi đang tạm dừng".into());
    }

    let seek_to = loaded.duration_sec * 0.55;
    player.seek(seek_to)?;
    wait_for(&player, "tua khi đang tạm dừng", |state, _| {
        (state.state == PlaybackState::Paused && (state.position_sec - seek_to).abs() < 0.002)
            .then_some(())
    })?;
    player.resume()?;
    wait_for(&player, "tiếp tục phát sau khi tua", |state, _| {
        (state.state == PlaybackState::Playing && state.position_sec >= seek_to + 0.12)
            .then_some(())
    })?;

    player.stop()?;
    wait_for(&player, "dừng và về đầu", |state, _| {
        (state.state == PlaybackState::Stopped && state.position_sec == 0.0).then_some(())
    })?;
    player.play(Some(loaded.duration_sec - 0.35))?;
    wait_for(
        &player,
        "nhận Finished từ thiết bị phát",
        |state, event| {
            (matches!(event, Some(PlaybackEvent::Finished { clip_id }) if clip_id == loaded.clip_id)
                && state.state == PlaybackState::Stopped
                && state.position_sec == state.duration_sec)
                .then_some(())
        },
    )?;

    player.play(None)?;
    wait_for(&player, "phát lại từ đầu", |state, _| {
        (state.state == PlaybackState::Playing && state.position_sec > 0.0).then_some(())
    })?;
    player.load_pcm(RATE, test_signal())?;
    wait_for(&player, "thay mẫu trong lúc phát", |state, event| {
        (matches!(event, Some(PlaybackEvent::Loaded { clip_id, .. }) if clip_id != loaded.clip_id)
            && state.state == PlaybackState::Stopped
            && state.position_sec == 0.0)
            .then_some(())
    })?;
    println!("PASS: phát, pause, seek, resume, stop, Finished và thay mẫu.");
    Ok(())
}

fn wait_for<T>(
    player: &PreviewPlayer,
    label: &str,
    mut check: impl FnMut(PlaybackSnapshot, Option<PlaybackEvent>) -> Option<T>,
) -> Result<T, Box<dyn Error>> {
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        let event = match player.try_event() {
            Some(PlaybackEvent::Error { error, .. }) => return Err(error.into()),
            event => event,
        };
        if let Some(value) = check(player.snapshot(), event) {
            println!("OK: {label}");
            return Ok(value);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        format!("Hết thời gian chờ {label}"),
    )
    .into())
}

fn test_signal() -> Arc<[f32]> {
    (0..RATE * 3)
        .map(|i| {
            let local = (i % RATE) as f32 / RATE as f32;
            let frequency = [330.0, 440.0, 550.0][(i / RATE) as usize];
            let edge = (local.min(1.0 - local) / 0.04).min(1.0);
            0.09 * edge * (TAU * frequency * local).sin()
        })
        .collect()
}
