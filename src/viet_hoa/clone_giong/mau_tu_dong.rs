//! Điểm tích hợp mẫu giọng tự động của Việt Hóa.
//! Các hàm đồng bộ gọi từ tác vụ nền, giống luồng clone giọng thủ công.
#![allow(dead_code)] // Giữ các API xử lý lô và phát nền cho các luồng gọi khác.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use voice_sample_core::{
    self as core, BatchError, BatchJob, BatchProgress, Config, ExtractError, ExtractResult,
};

pub fn cau_hinh() -> Config {
    let bundled = crate::duong_dan::cong_cu()
        .join("ffmpeg")
        .join("bin")
        .join("ffmpeg.exe");
    Config {
        ffmpeg_path: if bundled.is_file() {
            bundled
        } else {
            PathBuf::from("ffmpeg")
        },
        sample_rate: super::TAN_SO,
        voice_filter: true,
        ..Config::default()
    }
}

pub fn chuan_bi(
    nguon: &Path,
    wav: &Path,
    dung: &AtomicBool,
) -> Result<ExtractResult, ExtractError> {
    core::extract_best_voice_sample_cancellable(nguon, wav, &cau_hinh(), dung)
}

pub fn chuan_bi_hang_loat(
    jobs: &[BatchJob],
    bao_tien_do: impl Fn(BatchProgress) + Sync,
) -> Result<Vec<Result<ExtractResult, ExtractError>>, BatchError> {
    core::extract_batch(jobs, &cau_hinh(), bao_tien_do)
}

/// Nạp chính mẫu đã chọn để nghe trước khi clone hoặc lưu.
pub fn nap_nghe_thu(
    player: &core::preview::PreviewPlayer,
    mau: &ExtractResult,
) -> Result<(), core::preview::PreviewError> {
    player.load_wav(&mau.output_path)
}

/// Trả buffer 48 kHz cho clone_giong::nghe_thu và clone_giong::luu.
pub fn doc_mau(mau: &ExtractResult) -> anyhow::Result<Vec<f32>> {
    let bytes = std::fs::read(&mau.output_path)?;
    let (samples, sample_rate) = super::wwise::doc_wav(&bytes)?;
    anyhow::ensure!(
        sample_rate == super::TAN_SO,
        "Mẫu clone cần có tần số 48 kHz"
    );
    Ok(samples)
}
