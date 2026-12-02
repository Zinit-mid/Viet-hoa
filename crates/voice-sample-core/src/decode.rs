use crate::{
    analysis::{BestWindow, Sample, Scanner},
    check_cancel, Config, ExtractError,
};
use std::{
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
};

pub(crate) fn scan(
    input: &Path,
    config: &Config,
    cancel: Option<&AtomicBool>,
) -> Result<BestWindow, ExtractError> {
    let sample_rate = config.sample_rate.to_string();
    let mut command = Command::new(&config.ffmpeg_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-xerror",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(input)
        .args(["-vn", "-sn", "-dn"]);
    if config.voice_filter {
        // Send the original mono signal and the filtered mono signal in a single pipe.
        // This preserves clipping evidence that filtering can otherwise mask.
        let lowpass = (config.sample_rate * 45 / 100).min(8_000);
        let filter = format!(
            "[0:a:0]aresample={sample_rate},aformat=sample_fmts=flt:channel_layouts=mono,asplit=2[raw][voice];\
             [voice]highpass=f=80,lowpass=f={lowpass}[clean];\
             [raw][clean]join=inputs=2:channel_layout=stereo:map=0.0-FL|1.0-FR[out]"
        );
        command.args(["-filter_complex", &filter, "-map", "[out]", "-ac", "2"]);
    } else {
        command.args(["-map", "0:a:0", "-ac", "1"]);
    }
    let mut child = command
        .args([
            "-ar",
            &sample_rate,
            "-c:a",
            "pcm_f32le",
            "-f",
            "f32le",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| ExtractError::FfmpegStart {
            path: config.ffmpeg_path.clone(),
            source,
        })?;

    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(ExtractError::DecodeIo(io::Error::other(
            "thiếu pipe stderr",
        )));
    };
    let log = match thread::Builder::new()
        .name("voice-ffmpeg-stderr".into())
        .spawn(move || read_log(stderr))
    {
        Ok(log) => log,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ExtractError::DecodeIo(error));
        }
    };
    let mut scanner = Scanner::new(config);
    let pcm = child
        .stdout
        .take()
        .ok_or_else(|| ExtractError::DecodeIo(io::Error::other("thiếu pipe stdout")))
        .and_then(|stdout| read_pcm(stdout, config, &mut scanner, cancel));
    if pcm.is_err() {
        let _ = child.kill();
    }
    let status = child.wait();
    let details = log
        .join()
        .unwrap_or_else(|_| String::from("không đọc được nhật ký FFmpeg"));
    pcm?;
    let status = status.map_err(ExtractError::DecodeIo)?;
    if !status.success() {
        return Err(ExtractError::DecodeFailed { status, details });
    }
    scanner.finish()
}

fn read_log(mut stderr: impl Read) -> String {
    let mut captured = Vec::new();
    let _ = (&mut stderr).take(16_384).read_to_end(&mut captured);
    // Continue draining so that even a very noisy child cannot block on stderr.
    let _ = io::copy(&mut stderr, &mut io::sink());
    String::from_utf8_lossy(&captured).trim().to_owned()
}

fn read_pcm(
    mut source: impl Read,
    config: &Config,
    scanner: &mut Scanner,
    cancel: Option<&AtomicBool>,
) -> Result<(), ExtractError> {
    let bytes_per_sample = if config.voice_filter { 8 } else { 4 };
    let frame_samples = (config.sample_rate as usize + 12) / 25; // Approximately 40 ms.
    let mut bytes = vec![0; bytes_per_sample * frame_samples];
    loop {
        let mut len = 0;
        while len < bytes.len() {
            check_cancel(cancel)?;
            match source.read(&mut bytes[len..]) {
                Ok(0) => break,
                Ok(read) => len += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(ExtractError::DecodeIo(error)),
            }
        }
        if len % bytes_per_sample != 0 {
            return Err(ExtractError::DecodeIo(io::Error::new(
                io::ErrorKind::InvalidData,
                "mẫu f32le bị cắt dở",
            )));
        }
        let mut samples = Vec::with_capacity(len / bytes_per_sample);
        let mut raw_peak = 0.0_f32;
        for chunk in bytes[..len].chunks_exact(bytes_per_sample) {
            let raw = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let audio = if config.voice_filter {
                f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]])
            } else {
                raw
            };
            if !raw.is_finite() || !audio.is_finite() {
                return Err(ExtractError::DecodeIo(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "mẫu PCM chứa NaN hoặc Infinity",
                )));
            }
            raw_peak = raw_peak.max(raw.abs());
            samples.push(Sample {
                audio,
                clipped: raw.abs().max(audio.abs()) >= 0.99,
            });
        }
        scanner.push(samples, raw_peak);
        if len < bytes.len() {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_reading_an_incomplete_frame_after_cancel() {
        struct CancelAfterRead<'a>(&'a AtomicBool);

        impl Read for CancelAfterRead<'_> {
            fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
                assert!(!self.0.swap(true, std::sync::atomic::Ordering::Relaxed));
                out[..4].fill(0);
                Ok(4)
            }
        }

        let cancel = AtomicBool::new(false);
        let config = Config::default();
        let mut scanner = Scanner::new(&config);
        let result = read_pcm(
            CancelAfterRead(&cancel),
            &config,
            &mut scanner,
            Some(&cancel),
        );
        assert!(matches!(result, Err(ExtractError::Cancelled)));
    }
}
