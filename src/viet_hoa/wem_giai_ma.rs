//! Giải mã .wem (Wwise Vorbis) thành PCM ngay trong app – dự phòng khi thiếu vgmstream hoặc vgmstream lỗi.
//! Cách làm theo wemkit (github.com/coconutbird/wemkit, MIT, `decode.rs`): ww2ogg (BSD-3-Clause) dựng lại
//! Ogg Vorbis, thử bộ mã mặc định rồi bộ mã aoTuV, chỉ nhận bản qua kiểm tra hợp lệ; lewton giải Ogg.
//! Đã thử với .wem thật của Crimson Desert (24 kHz mono, bộ mã aoTuV): độ dài khớp ffprobe.

use std::io::Cursor;
use std::path::Path;

use anyhow::{anyhow, Result};

fn sang_ogg(wem: &[u8]) -> Result<Vec<u8>> {
    for aotuv in [false, true] {
        let ket = std::panic::catch_unwind(|| -> Option<Vec<u8>> {
            let bo_ma = if aotuv {
                ww2ogg::CodebookLibrary::aotuv_codebooks()
            } else {
                ww2ogg::CodebookLibrary::default_codebooks()
            }
            .ok()?;
            let mut ra = Vec::new();
            ww2ogg::WwiseRiffVorbis::new(Cursor::new(wem), bo_ma)
                .ok()?
                .generate_ogg(&mut ra)
                .ok()?;
            ww2ogg::validate(&ra).ok()?;
            Some(ra)
        });
        if let Ok(Some(ogg)) = ket {
            return Ok(ogg);
        }
    }
    Err(anyhow!(
        "không giải mã được .wem (không phải Wwise Vorbis?)"
    ))
}

/// .wem → (mẫu mono f32, tần số mẫu).
pub fn giai_ma(wem: &[u8]) -> Result<(Vec<f32>, u32)> {
    let ogg = sang_ogg(wem)?;
    let ket = std::panic::catch_unwind(|| -> Result<(Vec<f32>, u32)> {
        let mut doc = lewton::inside_ogg::OggStreamReader::new(Cursor::new(&ogg))
            .map_err(|e| anyhow!("Ogg hỏng: {e}"))?;
        let ts = doc.ident_hdr.audio_sample_rate;
        let kenh = (doc.ident_hdr.audio_channels as usize).max(1);
        let mut x = Vec::new();
        while let Some(goi) = doc
            .read_dec_packet_itl()
            .map_err(|e| anyhow!("Ogg hỏng: {e}"))?
        {
            for f in goi.chunks_exact(kenh) {
                x.push(f.iter().map(|v| *v as f32).sum::<f32>() / (kenh as f32 * 32768.0));
            }
        }
        if x.is_empty() || ts == 0 {
            return Err(anyhow!("không có âm thanh"));
        }
        Ok((x, ts))
    });
    ket.unwrap_or_else(|_| Err(anyhow!("giải mã Ogg lỗi")))
}

/// .wem (hoặc .fsb/.acb/.awb/.bnk) → WAV 16 bit. Thử giải mã thuần Rust trước, lỗi thì nhờ vgmstream-cli.
pub fn sang_wav(wem: &Path, ra: &Path) -> bool {
    if let Ok(b) = std::fs::read(wem) {
        if let Ok((x, ts)) = giai_ma(&b) {
            if super::wwise::ghi_wav16(ra, &x, ts).is_ok() && ra.is_file() {
                return true;
            }
        }
    }
    super::vgmstream::giai_ma_sang_wav(wem, ra)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn rac_khong_lam_sap() {
        assert!(giai_ma(b"khong phai wem").is_err());
        let mut gia = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        gia.extend([0xFFu8; 64]);
        assert!(giai_ma(&gia).is_err());
    }

    /// .wem thật: `WEM=<file.wem> cargo test --release -- --ignored wem_that --nocapture`
    #[test]
    #[ignore]
    fn wem_that() {
        let p = std::env::var("WEM").expect("WEM=<file>");
        let (x, ts) = giai_ma(&std::fs::read(&p).unwrap()).unwrap();
        let rms = (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
        let f0 = super::super::cd_giong::cao_do(&x, ts);
        eprintln!(
            "{p}: {ts} Hz, {:.2} s, rms {rms:.3}, F0 {f0:?}",
            x.len() as f64 / ts as f64
        );
        assert!(x.len() as f64 / ts as f64 > 0.5 && rms > 0.01);
    }
}
