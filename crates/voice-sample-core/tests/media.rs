use std::{error::Error, fs, path::Path, process::Command, sync::Mutex};
use voice_sample_core::{
    extract_batch, extract_best_voice_sample, BatchJob, Config, ExtractError, QualityWarning,
};

type TestResult = Result<(), Box<dyn Error>>;

fn ffmpeg_available() -> bool {
    let available = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        available || std::env::var_os("VOICE_SAMPLE_REQUIRE_FFMPEG").is_none(),
        "FFmpeg không có trên PATH"
    );
    available
}

fn signal(path: &Path, len: u32, sample: impl Fn(u32) -> f64) -> std::io::Result<()> {
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + 2 * len).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend([16, 0, 0, 0, 1, 0, 1, 0]);
    wav.extend(24_000_u32.to_le_bytes());
    wav.extend(48_000_u32.to_le_bytes());
    wav.extend([2, 0, 16, 0]);
    wav.extend(b"data");
    wav.extend((2 * len).to_le_bytes());
    for index in 0..len {
        wav.extend(
            ((sample(index) * 32_768.0)
                .round()
                .clamp(-32_768.0, 32_767.0) as i16)
                .to_le_bytes(),
        );
    }
    fs::write(path, wav)
}

fn voice_like(index: u32) -> f64 {
    let t = f64::from(index) / 24_000.0;
    let angle = std::f64::consts::TAU * 143.0 * t + 0.7 * (8.0 * t).sin();
    let amplitude = 0.8 + 0.2 * (17.0 * t).sin();
    amplitude * (0.16 * angle.sin() + 0.08 * (3.0 * angle).sin() + 0.065 * (7.0 * angle).sin())
}

#[test]
fn scans_audio_after_two_minutes_and_writes_exact_pcm() -> TestResult {
    if !ffmpeg_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("giọng mẫu cuối.wav");
    let out = dir.path().join("kết quả.wav");
    signal(&input, 24_000 * 131 + 137, |i| {
        if i < 24_000 * 123 {
            0.0
        } else {
            voice_like(i)
        }
    })?;
    let config = Config {
        voice_filter: true,
        ..Config::default()
    };
    let result = extract_best_voice_sample(&input, &out, &config)?;
    let wav = fs::read(out)?;
    assert_eq!(result.duration_sec, 8.0);
    assert!(
        result.start_sec > 122.5 && result.speech_ratio > 0.95,
        "{result:?}"
    );
    assert_eq!(wav.len(), 44 + 24_000 * 8 * 2);
    assert_eq!(&wav[20..28], &[1, 0, 1, 0, 192, 93, 0, 0]);
    assert_eq!(&wav[34..36], &[16, 0]);
    Ok(())
}

#[test]
fn reads_video_container_and_preserves_short_duration() -> TestResult {
    if !ffmpeg_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let wav = dir.path().join("short.wav");
    let video = dir.path().join("stereo input.mkv");
    let output = dir.path().join("ref.wav");
    signal(&wav, 24_000 * 2 + 3_000, voice_like)?;
    let ffmpeg = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=64x64:r=8:d=3",
            "-i",
        ])
        .arg(&wav)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c:v",
            "mpeg4",
            "-ac",
            "2",
            "-c:a",
            "flac",
            "-shortest",
        ])
        .arg(&video)
        .output()?;
    assert!(
        ffmpeg.status.success(),
        "{}",
        String::from_utf8_lossy(&ffmpeg.stderr)
    );
    let config = Config {
        sample_rate: 16_000,
        ..Config::default()
    };
    let result = extract_best_voice_sample(video, &output, &config)?;
    assert_eq!(result.duration_sec, 2.125);
    assert_eq!(result.start_sec, 0.0);
    assert!(result.is_shorter_than_target);
    assert!(result.warnings.contains(&QualityWarning::ShorterThanTarget));
    assert_eq!(fs::metadata(output)?.len(), 44 + 34_000 * 2);
    Ok(())
}

#[test]
fn distinguishes_silence_and_non_speech_and_leaves_output_untouched() -> TestResult {
    if !ffmpeg_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("quiet.wav");
    let output = dir.path().join("existing.wav");
    fs::write(&output, b"existing file")?;
    signal(&input, 24_000, |_| 0.0)?;
    let config = Config::default();
    assert!(matches!(
        extract_best_voice_sample(&input, &output, &config),
        Err(ExtractError::Silence)
    ));
    signal(&input, 24_000, |i| {
        (std::f64::consts::TAU * 440.0 * f64::from(i) / 24_000.0).sin() * 0.2
    })?;
    assert!(matches!(
        extract_best_voice_sample(&input, &output, &config),
        Err(ExtractError::NoSpeech)
    ));
    assert_eq!(fs::read(&output)?, b"existing file");
    Ok(())
}

#[test]
fn batch_keeps_successes_and_reports_each_completion() -> TestResult {
    if !ffmpeg_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("voice.wav");
    signal(&input, 24_000, voice_like)?;
    let jobs = [
        BatchJob {
            input_path: input,
            output_path: dir.path().join("ref.wav"),
        },
        BatchJob {
            input_path: dir.path().join("missing.wav"),
            output_path: dir.path().join("absent.wav"),
        },
    ];
    let progress = Mutex::new(Vec::new());
    let results = extract_batch(&jobs, &Config::default(), |event| {
        if let Ok(mut progress) = progress.lock() {
            progress.push(event);
        }
    })?;
    assert!(results[0].is_ok() && results[1].is_err());
    let progress = progress
        .into_inner()
        .map_err(|_| "progress lock poisoned")?;
    assert_eq!(progress.len(), 2);
    assert_eq!((progress[0].completed, progress[1].completed), (1, 2));
    for event in progress {
        assert_eq!(event.succeeded, results[event.job_index].is_ok());
    }
    Ok(())
}

#[test]
fn decodes_common_audio_formats() -> TestResult {
    if !ffmpeg_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("voice.wav");
    signal(&source, 24_000 * 2, voice_like)?;
    let config = Config::default();
    for (extension, encoder) in [
        ("mp3", "libmp3lame"),
        ("m4a", "aac"),
        ("ogg", "libvorbis"),
        ("flac", "flac"),
    ] {
        let encoded = dir.path().join(format!("voice.{extension}"));
        let conversion = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(&source)
            .args(["-c:a", encoder])
            .arg(&encoded)
            .output()?;
        if String::from_utf8_lossy(&conversion.stderr).contains("Unknown encoder") {
            eprintln!("Bỏ qua encoder FFmpeg tùy chọn {encoder}");
            continue;
        }
        assert!(
            conversion.status.success(),
            "{}",
            String::from_utf8_lossy(&conversion.stderr)
        );
        let result = extract_best_voice_sample(
            &encoded,
            dir.path().join(format!("{extension}.wav")),
            &config,
        )?;
        assert!(result.is_shorter_than_target && result.duration_sec > 1.9);
    }
    Ok(())
}
