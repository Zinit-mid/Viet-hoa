//! Extract a clean speech reference from a local media file.

mod analysis;
mod decode;
mod wav;

#[cfg(feature = "preview")]
pub mod preview;

use rayon::prelude::*;
use std::{
    collections::HashSet,
    fs, io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};
use thiserror::Error;

pub const TARGET_DURATION_SEC: u32 = 8;

#[derive(Clone, Debug)]
pub struct Config {
    pub ffmpeg_path: PathBuf,
    pub sample_rate: u32,
    /// Steps are rounded to the nearest sample. The final full window is also examined.
    pub step: Duration,
    pub voice_filter: bool,
    /// Each worker has its own FFmpeg process and bounded rolling buffer.
    pub max_parallel_jobs: NonZeroUsize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ffmpeg_path: "ffmpeg".into(),
            sample_rate: 24_000,
            step: Duration::from_millis(250),
            voice_filter: false,
            max_parallel_jobs: NonZeroUsize::new(2).unwrap_or(NonZeroUsize::MIN),
        }
    }
}

impl Config {
    fn validate(&self) -> Result<(), ExtractError> {
        if !(8_000..=96_000).contains(&self.sample_rate) {
            return Err(ExtractError::InvalidConfig(
                "sample_rate phải từ 8 000 đến 96 000 Hz",
            ));
        }
        if !(Duration::from_millis(10)..=Duration::from_secs(TARGET_DURATION_SEC.into()))
            .contains(&self.step)
        {
            return Err(ExtractError::InvalidConfig("step phải từ 10 ms đến 8 giây"));
        }
        if self.ffmpeg_path.as_os_str().is_empty() {
            return Err(ExtractError::InvalidConfig("ffmpeg_path đang trống"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QualityWarning {
    ShorterThanTarget,
    SparseSpeech,
    QuietSpeech,
    ClippingDetected,
}

#[derive(Clone, Debug)]
pub struct ExtractResult {
    pub output_path: PathBuf,
    pub start_sec: f64,
    pub duration_sec: f64,
    /// Relative score from 0 to 100. It is not a probability.
    pub quality_score: f64,
    pub speech_ratio: f64,
    pub clipping_ratio: f64,
    pub is_shorter_than_target: bool,
    pub warnings: Vec<QualityWarning>,
}

#[derive(Debug, Error)]
pub enum ExtractError {
    #[error("Đã hủy chọn mẫu tự động")]
    Cancelled,
    #[error("Cấu hình không hợp lệ ({0})")]
    InvalidConfig(&'static str),
    #[error("Không đọc được tệp đầu vào {path}: {source}")]
    Input {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Đầu vào phải là một tệp ({0})")]
    NotAFile(PathBuf),
    #[error("Đầu ra cần có tên tệp WAV ({0})")]
    InvalidOutput(PathBuf),
    #[error("Đường dẫn đầu ra trùng với tệp đầu vào ({0})")]
    SameInputAndOutput(PathBuf),
    #[error("Không khởi động được FFmpeg tại {path}: {source}")]
    FfmpegStart {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Không đọc được luồng PCM từ FFmpeg: {0}")]
    DecodeIo(#[source] io::Error),
    #[error("FFmpeg không giải mã được luồng âm thanh ({status}): {details}")]
    DecodeFailed {
        status: std::process::ExitStatus,
        details: String,
    },
    #[error("FFmpeg không trả về mẫu âm thanh")]
    EmptyAudio,
    #[error("Tệp âm thanh im lặng")]
    Silence,
    #[error("Không phát hiện đủ tín hiệu giống giọng nói")]
    NoSpeech,
    #[error("Không ghi được WAV tại {path}: {source}")]
    Output {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Scan the first audio track and atomically write a mono PCM16 WAV after a successful decode.
/// `start_sec` is relative to the first decoded audio sample. This function is synchronous.
pub fn extract_best_voice_sample(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    config: &Config,
) -> Result<ExtractResult, ExtractError> {
    config.validate()?;
    extract(input.as_ref(), output.as_ref(), config, None)
}

/// Stop decoding when the caller sets the cancellation flag.
pub fn extract_best_voice_sample_cancellable(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    config: &Config,
    cancel: &AtomicBool,
) -> Result<ExtractResult, ExtractError> {
    config.validate()?;
    extract(input.as_ref(), output.as_ref(), config, Some(cancel))
}

fn check_cancel(cancel: Option<&AtomicBool>) -> Result<(), ExtractError> {
    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(ExtractError::Cancelled);
    }
    Ok(())
}

fn extract(
    input: &Path,
    output: &Path,
    config: &Config,
    cancel: Option<&AtomicBool>,
) -> Result<ExtractResult, ExtractError> {
    check_cancel(cancel)?;
    let output_path = std::path::absolute(output).map_err(|source| ExtractError::Output {
        path: output.into(),
        source,
    })?;
    if !output_path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        return Err(ExtractError::InvalidOutput(output_path));
    }
    let input_path = std::path::absolute(input).map_err(|source| ExtractError::Input {
        path: input.into(),
        source,
    })?;
    let metadata = fs::metadata(&input_path).map_err(|source| ExtractError::Input {
        path: input_path.clone(),
        source,
    })?;
    if !metadata.is_file() {
        return Err(ExtractError::NotAFile(input_path));
    }
    let input_id = normalized_path(&input_path).map_err(|source| ExtractError::Input {
        path: input_path.clone(),
        source,
    })?;
    let output_id = normalized_path(&output_path).map_err(|source| ExtractError::Output {
        path: output_path.clone(),
        source,
    })?;
    if input_id == output_id {
        return Err(ExtractError::SameInputAndOutput(output_path));
    }

    let best = decode::scan(&input_path, config, cancel)?;
    check_cancel(cancel)?;
    wav::write_atomic(&output_path, config.sample_rate, &best.samples).map_err(|source| {
        ExtractError::Output {
            path: output_path.clone(),
            source,
        }
    })?;

    let rate = f64::from(config.sample_rate);
    let duration_sec = best.samples.len() as f64 / rate;
    let is_shorter_than_target =
        best.samples.len() < config.sample_rate as usize * TARGET_DURATION_SEC as usize;
    let mut warnings = Vec::new();
    if is_shorter_than_target {
        warnings.push(QualityWarning::ShorterThanTarget);
    }
    if best.metrics.speech_ratio < 0.6 {
        warnings.push(QualityWarning::SparseSpeech);
    }
    if best.metrics.speech_dbfs < -32.0 {
        warnings.push(QualityWarning::QuietSpeech);
    }
    if best.metrics.clipping_ratio > 0.0 {
        warnings.push(QualityWarning::ClippingDetected);
    }
    Ok(ExtractResult {
        output_path,
        start_sec: best.start as f64 / rate,
        duration_sec,
        quality_score: best.metrics.score,
        speech_ratio: best.metrics.speech_ratio,
        clipping_ratio: best.metrics.clipping_ratio,
        is_shorter_than_target,
        warnings,
    })
}

#[derive(Clone, Debug)]
pub struct BatchJob {
    pub input_path: PathBuf,
    pub output_path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct BatchProgress {
    /// Job index in the original input, zero-based.
    pub job_index: usize,
    pub completed: usize,
    pub total: usize,
    pub succeeded: bool,
}

#[derive(Debug, Error)]
pub enum BatchError {
    #[error(transparent)]
    Config(#[from] ExtractError),
    #[error("Hai tác vụ có cùng đường dẫn đầu ra ({0})")]
    DuplicateOutput(PathBuf),
    #[error("Đầu ra ghi vào đường dẫn một tệp đầu vào của lô ({0})")]
    OutputIsInput(PathBuf),
    #[error("Không khởi tạo được các luồng xử lý: {0}")]
    WorkerPool(#[from] rayon::ThreadPoolBuildError),
}

/// Returns one result per job in input order, even when individual jobs fail.
/// The callback is serialized on worker threads. Keep it short and forward to a UI channel if needed.
/// Call this synchronous function from a background task when integrating with a UI.
pub fn extract_batch<F>(
    jobs: &[BatchJob],
    config: &Config,
    on_progress: F,
) -> Result<Vec<Result<ExtractResult, ExtractError>>, BatchError>
where
    F: Fn(BatchProgress) + Sync,
{
    config.validate()?;
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    validate_batch_paths(jobs)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(config.max_parallel_jobs.get().min(jobs.len()))
        .build()?;
    let completed = Mutex::new(0);
    Ok(pool.install(|| {
        jobs.par_iter()
            .enumerate()
            .map(|(job_index, job)| {
                let result = extract(&job.input_path, &job.output_path, config, None);
                let mut completed = completed
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner());
                *completed += 1;
                on_progress(BatchProgress {
                    job_index,
                    completed: *completed,
                    total: jobs.len(),
                    succeeded: result.is_ok(),
                });
                result
            })
            .collect()
    }))
}

fn validate_batch_paths(jobs: &[BatchJob]) -> Result<(), BatchError> {
    let inputs: HashSet<_> = jobs
        .iter()
        .filter_map(|job| normalized_path(&job.input_path).ok())
        .collect();
    let mut outputs = HashSet::new();
    for job in jobs {
        // An inaccessible parent is reported in that job's own result.
        if let Ok(path) = normalized_path(&job.output_path) {
            if inputs.contains(&path) {
                return Err(BatchError::OutputIsInput(job.output_path.clone()));
            }
            if !outputs.insert(path) {
                return Err(BatchError::DuplicateOutput(job.output_path.clone()));
            }
        }
    }
    Ok(())
}

fn normalized_path(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let resolved = match fs::canonicalize(&absolute) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match (absolute.parent(), absolute.file_name()) {
                (Some(parent), Some(name)) => fs::canonicalize(parent)?.join(name),
                _ => return Err(error),
            }
        }
        Err(error) => return Err(error),
    };
    #[cfg(windows)]
    let resolved = PathBuf::from(resolved.to_string_lossy().to_lowercase());
    Ok(resolved)
}
