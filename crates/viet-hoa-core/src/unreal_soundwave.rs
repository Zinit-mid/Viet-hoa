//! Đọc và vá âm thanh Ogg Vorbis nhúng trong UE4 `USoundWave` (`.uasset` + `.uexp`).
//!
//! Trong UE4 (vd UE 4.22 Remnant: From the Ashes), `USoundWave` lưu luồng `OggS` ngay bên trong
//! file `.uexp` sau đầu mục `FByteBulkData`:
//!   - `ElementCount: i32` (độ dài byte OGG)
//!   - `SizeOnDisk:   i32` (bằng `ElementCount`)
//!   - `OffsetInFile: i64`
//!   - `[u8; ElementCount]` bắt đầu bằng `b"OggS"`
//!
//! Khi thay luồng OGG mới (khác độ dài):
//!   - Cập nhật `ElementCount` và `SizeOnDisk` trong `.uexp`, thay đoạn `OggS`.
//!   - Cập nhật `SerialSize` (`uexp.len() - 4`) và `BulkDataStartOffset` (`uasset.len() + uexp.len() - 4`)
//!     trong `.uasset` để UE4 nạp đúng không bị lỗi kích thước.

use anyhow::{bail, Result};

const OGG_MAGIC: &[u8; 4] = b"OggS";
const VORBIS_ID: &[u8; 7] = b"\x01vorbis";

/// Tìm vị trí và độ dài `(offset, len)` của luồng `OggS` bên trong file `.uexp` của `USoundWave`.
/// Kiểm tra chắc chắn 2 trường `ElementCount == SizeOnDisk` ngay trước `OffsetInFile` + `OggS`.
pub fn tim_ogg_trong_uexp(uexp: &[u8]) -> Option<(usize, usize)> {
    if uexp.len() < 64 {
        return None;
    }
    let mut i = 16usize;
    while i + 4 <= uexp.len() {
        if &uexp[i..i + 4] == OGG_MAGIC {
            let elem = i32::from_le_bytes(uexp[i - 16..i - 12].try_into().ok()?);
            let disk = i32::from_le_bytes(uexp[i - 12..i - 8].try_into().ok()?);
            if elem > 128 && elem == disk {
                let len = elem as usize;
                if i + len <= uexp.len() {
                    return Some((i, len));
                }
            }
        }
        i += 1;
    }
    None
}

/// Trích luồng Ogg Vorbis nhúng từ `.uexp`.
pub fn trich_ogg(uexp: &[u8]) -> Option<&[u8]> {
    let (vt, dai) = tim_ogg_trong_uexp(uexp)?;
    Some(&uexp[vt..vt + dai])
}

/// Đọc nhanh `(thời_lượng_giây, sample_rate, số_kênh)` từ luồng Ogg Vorbis thuần Rust (không cần ffprobe).
pub fn doc_thong_tin_ogg(ogg: &[u8]) -> Option<(f64, u32, u32)> {
    if ogg.len() < 58 || &ogg[..4] != OGG_MAGIC {
        return None;
    }
    let mut pos = 0usize;
    let mut sr = 0u32;
    let mut kenh = 0u32;
    let mut granule_cuoi = 0i64;
    while pos + 27 <= ogg.len() && &ogg[pos..pos + 4] == OGG_MAGIC {
        let g = i64::from_le_bytes(ogg[pos + 6..pos + 14].try_into().ok()?);
        if g > 0 {
            granule_cuoi = g;
        }
        let n_seg = ogg[pos + 26] as usize;
        if pos + 27 + n_seg > ogg.len() {
            break;
        }
        let body_len: usize = ogg[pos + 27..pos + 27 + n_seg]
            .iter()
            .map(|&b| b as usize)
            .sum();
        let body_start = pos + 27 + n_seg;
        if body_start + body_len > ogg.len() {
            break;
        }
        if sr == 0 && body_len >= 16 && &ogg[body_start..body_start + 7] == VORBIS_ID {
            kenh = ogg[body_start + 11] as u32;
            sr = u32::from_le_bytes(ogg[body_start + 12..body_start + 16].try_into().ok()?);
        }
        pos = body_start + body_len;
    }
    if sr == 0 || kenh == 0 || granule_cuoi <= 0 {
        return None;
    }
    let giay = granule_cuoi as f64 / sr as f64;
    (giay > 0.05).then_some((giay, sr, kenh))
}

fn thay_i64_le(buf: &mut [u8], cu: i64, moi: i64) -> usize {
    let cu_b = cu.to_le_bytes();
    let moi_b = moi.to_le_bytes();
    let mut dem = 0usize;
    let mut i = 0usize;
    while i + 8 <= buf.len() {
        if buf[i..i + 8] == cu_b {
            buf[i..i + 8].copy_from_slice(&moi_b);
            dem += 1;
            i += 8;
        } else {
            i += 1;
        }
    }
    dem
}

/// Thay luồng OGG bên trong cặp `(.uasset, .uexp)` và cập nhật kích thước liên quan.
pub fn thay_ogg_soundwave(
    uasset: &[u8],
    uexp: &[u8],
    ogg_moi: &[u8],
) -> Result<(Vec<u8>, Vec<u8>)> {
    if ogg_moi.len() < 32 || &ogg_moi[..4] != OGG_MAGIC {
        bail!("dữ liệu thay thế không phải Ogg Vorbis hợp lệ");
    }
    let Some((vt, dai_cu)) = tim_ogg_trong_uexp(uexp) else {
        bail!("không thấy luồng OggS hợp lệ trong file .uexp");
    };
    let dai_moi = ogg_moi.len();
    let mut uexp_moi = Vec::with_capacity(uexp.len() - dai_cu + dai_moi);
    uexp_moi.extend_from_slice(&uexp[..vt - 16]);
    uexp_moi.extend_from_slice(&(dai_moi as i32).to_le_bytes()); // ElementCount
    uexp_moi.extend_from_slice(&(dai_moi as i32).to_le_bytes()); // SizeOnDisk
    uexp_moi.extend_from_slice(&uexp[vt - 8..vt]); // OffsetInFile
    uexp_moi.extend_from_slice(ogg_moi);
    uexp_moi.extend_from_slice(&uexp[vt + dai_cu..]);

    let mut uasset_moi = uasset.to_vec();
    if uexp.len() >= 4 && uexp_moi.len() >= 4 {
        let serial_cu = (uexp.len() - 4) as i64;
        let serial_moi = (uexp_moi.len() - 4) as i64;
        if serial_cu != serial_moi {
            // Cập nhật SerialSize trong ExportMap (i64)
            thay_i64_le(&mut uasset_moi, serial_cu, serial_moi);
            // Cập nhật BulkDataStartOffset trong PackageFileSummary nếu có
            let bulk_cu = uasset.len() as i64 + serial_cu;
            let bulk_moi = uasset.len() as i64 + serial_moi;
            thay_i64_le(&mut uasset_moi, bulk_cu, bulk_moi);
        }
    }
    Ok((uasset_moi, uexp_moi))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tao_ogg_gia(sr: u32, kenh: u8, mau: i64) -> Vec<u8> {
        let mut ogg = Vec::new();
        // Page 0: Vorbis identification header
        let mut body0 = vec![0u8; 30];
        body0[0..7].copy_from_slice(VORBIS_ID);
        body0[11] = kenh;
        body0[12..16].copy_from_slice(&sr.to_le_bytes());
        ogg.extend_from_slice(OGG_MAGIC);
        ogg.push(0); // version
        ogg.push(2); // BOS
        ogg.extend_from_slice(&0i64.to_le_bytes()); // granule
        ogg.extend_from_slice(&1u32.to_le_bytes()); // serial
        ogg.extend_from_slice(&0u32.to_le_bytes()); // seq
        ogg.extend_from_slice(&0u32.to_le_bytes()); // crc
        ogg.push(1); // segments
        ogg.push(body0.len() as u8);
        ogg.extend_from_slice(&body0);
        // Page 1: audio data with final granule
        let body1 = vec![0xAAu8; 200];
        ogg.extend_from_slice(OGG_MAGIC);
        ogg.push(0);
        ogg.push(4); // EOS
        ogg.extend_from_slice(&mau.to_le_bytes());
        ogg.extend_from_slice(&1u32.to_le_bytes());
        ogg.extend_from_slice(&1u32.to_le_bytes());
        ogg.extend_from_slice(&0u32.to_le_bytes());
        ogg.push(1);
        ogg.push(body1.len() as u8);
        ogg.extend_from_slice(&body1);
        ogg
    }

    #[test]
    fn trich_va_va_soundwave() {
        let ogg_cu = tao_ogg_gia(48000, 1, 96000); // 2.0 giây
        let info = doc_thong_tin_ogg(&ogg_cu).unwrap();
        assert!((info.0 - 2.0).abs() < 1e-6);
        assert_eq!(info.1, 48000);
        assert_eq!(info.2, 1);

        let mut uexp = vec![0u8; 40];
        uexp.extend_from_slice(&(ogg_cu.len() as i32).to_le_bytes());
        uexp.extend_from_slice(&(ogg_cu.len() as i32).to_le_bytes());
        uexp.extend_from_slice(&1234i64.to_le_bytes());
        uexp.extend_from_slice(&ogg_cu);
        uexp.extend_from_slice(&[0u8; 20]);
        uexp.extend_from_slice(&0x9E2A_83C1u32.to_le_bytes());

        assert_eq!(trich_ogg(&uexp).unwrap(), ogg_cu.as_slice());

        let serial_cu = (uexp.len() - 4) as i64;
        let mut uasset = vec![0u8; 80];
        let bulk_cu = uasset.len() as i64 + serial_cu;
        uasset[16..24].copy_from_slice(&bulk_cu.to_le_bytes());
        uasset[56..64].copy_from_slice(&serial_cu.to_le_bytes());

        let mut ogg_moi = tao_ogg_gia(48000, 1, 144000); // 3.0 giây
        ogg_moi.extend_from_slice(&[0x55u8; 100]);
        let (ua2, ue2) = thay_ogg_soundwave(&uasset, &uexp, &ogg_moi).unwrap();

        assert_eq!(trich_ogg(&ue2).unwrap(), ogg_moi.as_slice());
        let serial_moi = (ue2.len() - 4) as i64;
        assert_eq!(i64::from_le_bytes(ua2[56..64].try_into().unwrap()), serial_moi);
        assert_eq!(
            i64::from_le_bytes(ua2[16..24].try_into().unwrap()),
            ua2.len() as i64 + serial_moi
        );
    }
}
