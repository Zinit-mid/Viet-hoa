//! Tự tìm khóa AES-256 trong file thực thi `*-Win64-Shipping.exe` của game Unreal Engine 4/5
//! (thuần Rust, không cần QuickBMS) và kiểm chứng trực tiếp với file `.pak` mã hóa của game.

use std::path::{Path, PathBuf};

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
use aes::Aes256;
use anyhow::{bail, Context, Result};

use crate::unreal_pak::Pak;

/// Định dạng khóa 32 byte thành chuỗi `0x...` (64 ký tự hex viết hoa).
pub fn dinh_dang_khoa(k: &[u8; 32]) -> String {
    let mut s = String::with_capacity(66);
    s.push_str("0x");
    for b in k {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02X}");
    }
    s
}

/// Tìm các file `.exe` thực thi chính của game Unreal (ưu tiên `*-Win64-Shipping.exe`, `*-WinGDK-Shipping.exe`, kích thước lớn nhất).
pub fn tim_file_exe_game(thu_muc: &Path) -> Vec<PathBuf> {
    fn quet(d: &Path, sau: usize, ra: &mut Vec<(u8, u64, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let ten = e.file_name().to_string_lossy().to_lowercase();
            if p.is_dir() {
                if sau < 4
                    && !matches!(
                        ten.as_str(),
                        "content" | "saved" | "intermediate" | "logs" | "_viet_hoa_goc"
                    )
                {
                    quet(&p, sau + 1, ra);
                }
            } else if ten.ends_with(".exe") {
                let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
                // Bỏ qua launcher/crashreporter nhỏ (< 10 MB)
                if sz < 10 * 1024 * 1024
                    || ten.contains("crashreport")
                    || ten.contains("unrealcef")
                    || ten.contains("prereq")
                    || ten.contains("unins")
                {
                    continue;
                }
                let uu = if ten.contains("shipping") {
                    0
                } else if ten.contains("win64") || ten.contains("wingdk") {
                    1
                } else {
                    2
                };
                ra.push((uu, sz, p));
            }
        }
    }
    let mut ds = Vec::new();
    quet(thu_muc, 0, &mut ds);
    ds.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    ds.into_iter().map(|(_, _, p)| p).collect()
}

/// Kiểm tra nhanh 16 byte đầu chỉ mục `.pak` sau khi giải mã AES-256-ECB có phải là `FString`
/// điểm gắn hợp lệ (vd `"../../../\0"`) không. Mất ~200 ns cho mỗi khóa ứng viên.
fn kiem_tra_nhanh(khoi_ma_hoa: &[u8; 16], khoa: &[u8; 32]) -> bool {
    let Ok(c) = Aes256::new_from_slice(khoa) else {
        return false;
    };
    let mut b = *khoi_ma_hoa;
    c.decrypt_block(GenericArray::from_mut_slice(&mut b));
    let len = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if (4..=128).contains(&len) {
        let n = (len as usize).min(12);
        let slice = &b[4..4 + n];
        if (len as usize) <= 12 {
            // Chuỗi kết thúc ngay trong khối 16 byte đầu: byte cuối phải là '\0'
            if slice[n - 1] != 0 {
                return false;
            }
            let body = &slice[..n - 1];
            if body.is_empty() {
                return false;
            }
            // Điểm gắn Unreal thường bắt đầu bằng "../" hoặc "/" hoặc chữ cái
            return body
                .iter()
                .all(|&x| x == b'.' || x == b'/' || x == b'\\' || x == b'_' || x == b'-' || x.is_ascii_alphanumeric());
        } else {
            return slice
                .iter()
                .all(|&x| x == b'.' || x == b'/' || x == b'\\' || x == b'_' || x == b'-' || x.is_ascii_alphanumeric());
        }
    }
    if (-128..=-4).contains(&len) {
        // UTF-16LE FString
        return b[5] == 0
            && b[7] == 0
            && b[9] == 0
            && b[11] == 0
            && b[13] == 0
            && b[15] == 0
            && b[4].is_ascii_graphic();
    }
    false
}

fn giai_ma_base64_32(s: &[u8]) -> Option<[u8; 32]> {
    if s.len() != 44 || s[43] != b'=' {
        return None;
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut ra = [0u8; 32];
    let mut o = 0usize;
    for chunk in s.chunks_exact(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let c = val(chunk[2])?;
        let d = if chunk[3] == b'=' { 0 } else { val(chunk[3])? };
        if o < 32 {
            ra[o] = (a << 2) | (b >> 4);
            o += 1;
        }
        if o < 32 {
            ra[o] = (b << 4) | (c >> 2);
            o += 1;
        }
        if chunk[3] != b'=' && o < 32 {
            ra[o] = (c << 6) | d;
            o += 1;
        }
    }
    (o == 32).then_some(ra)
}

fn giai_ma_hex_32(s: &[u8]) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let hex = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut ra = [0u8; 32];
    for i in 0..32 {
        ra[i] = (hex(s[i * 2])? << 4) | hex(s[i * 2 + 1])?;
    }
    Some(ra)
}

/// Đếm số giá trị byte khác nhau trong 32 byte (khóa AES ngẫu nhiên thường có >= 22 byte khác nhau).
fn do_da_dang_byte(w: &[u8; 32]) -> u32 {
    let mut bits = [0u64; 4];
    for &b in w {
        bits[(b >> 6) as usize] |= 1u64 << (b & 63);
    }
    bits[0].count_ones() + bits[1].count_ones() + bits[2].count_ones() + bits[3].count_ones()
}

struct PeSection {
    name: String,
    rva: usize,
    raw_ptr: usize,
    raw_sz: usize,
}

/// Lấy danh sách PE sections (kèm `VirtualAddress` để giải địa chỉ `[rip + disp32]`).
fn doc_pe_sections(exe: &[u8]) -> Vec<PeSection> {
    if exe.len() < 0x100 || &exe[0..2] != b"MZ" {
        return Vec::new();
    }
    let pe_off = u32::from_le_bytes([exe[0x3C], exe[0x3D], exe[0x3E], exe[0x3F]]) as usize;
    if pe_off + 24 > exe.len() || &exe[pe_off..pe_off + 4] != b"PE\0\0" {
        return Vec::new();
    }
    let num_sec = u16::from_le_bytes([exe[pe_off + 6], exe[pe_off + 7]]) as usize;
    let opt_sz = u16::from_le_bytes([exe[pe_off + 20], exe[pe_off + 21]]) as usize;
    let sec_off = pe_off + 24 + opt_sz;
    let mut ra = Vec::new();
    for i in 0..num_sec {
        let p = sec_off + i * 40;
        if p + 40 > exe.len() {
            break;
        }
        let name = String::from_utf8_lossy(&exe[p..p + 8])
            .trim_end_matches('\0')
            .to_string();
        let rva = u32::from_le_bytes([exe[p + 12], exe[p + 13], exe[p + 14], exe[p + 15]]) as usize;
        let raw_sz = u32::from_le_bytes([exe[p + 16], exe[p + 17], exe[p + 18], exe[p + 19]]) as usize;
        let raw_ptr = u32::from_le_bytes([exe[p + 20], exe[p + 21], exe[p + 22], exe[p + 23]]) as usize;
        if raw_ptr < exe.len() && raw_sz >= 32 {
            let len = raw_sz.min(exe.len() - raw_ptr);
            ra.push(PeSection {
                name,
                rva,
                raw_ptr,
                raw_sz: len,
            });
        }
    }
    ra
}

fn rva_sang_file(sections: &[PeSection], rva: usize) -> Option<usize> {
    for s in sections {
        if rva >= s.rva && rva < s.rva + s.raw_sz {
            return Some(s.raw_ptr + (rva - s.rva));
        }
    }
    None
}

/// Thử ghép 8 hằng số 32-bit liên tiếp (trong cửa sổ `cua_so` byte lệnh) thành khóa 32 byte.
fn thu_chuoi_imm32(
    ds: &[(usize, [u8; 4])],
    cua_so: usize,
    xac_nhan: &dyn Fn([u8; 32]) -> bool,
) -> Option<[u8; 32]> {
    if ds.len() < 8 {
        return None;
    }
    for w in ds.windows(8) {
        if w[7].0 - w[0].0 <= cua_so {
            let mut k = [0u8; 32];
            for (idx, (_, b4)) in w.iter().enumerate() {
                k[idx * 4..idx * 4 + 4].copy_from_slice(b4);
            }
            if do_da_dang_byte(&k) >= 18 && xac_nhan(k) {
                return Some(k);
            }
        }
    }
    None
}

/// Quét file `.exe` của game để tìm khóa AES-256 mở được `pak_path`.
pub fn tim_khoa_aes_trong_exe(
    exe_path: &Path,
    pak_path: &Path,
    bao: &dyn Fn(&str),
) -> Result<Option<[u8; 32]>> {
    let Some(khoi) = Pak::khoi_chi_muc_ma_hoa(pak_path)? else {
        bail!("file .pak này không mã hóa chỉ mục");
    };
    let ten_exe = exe_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    bao(&format!("Đang đọc {ten_exe}..."));
    let exe = std::fs::read(exe_path).with_context(|| format!("đọc {}", exe_path.display()))?;

    let xac_nhan = |k: [u8; 32]| -> bool {
        if !kiem_tra_nhanh(&khoi, &k) {
            return false;
        }
        Pak::mo_voi_khoa(pak_path, Some(k)).is_ok()
    };

    // Bước 1: Quét chuỗi Base64 (44 ký tự kết thúc '=') và chuỗi Hex (64 hoặc 0x+64 ký tự)
    bao(&format!("Bước 1/4: quét chuỗi Base64 & Hex trong {ten_exe}..."));
    let mut i = 0usize;
    while i + 44 <= exe.len() {
        let b = exe[i];
        if b.is_ascii_alphanumeric() || b == b'+' || b == b'/' {
            let mut j = i;
            while j < exe.len()
                && j - i <= 68
                && (exe[j].is_ascii_alphanumeric()
                    || exe[j] == b'+'
                    || exe[j] == b'/'
                    || exe[j] == b'=')
            {
                j += 1;
            }
            let len = j - i;
            if len == 44 && exe[j - 1] == b'=' {
                if let Some(k) = giai_ma_base64_32(&exe[i..j]) {
                    if xac_nhan(k) {
                        return Ok(Some(k));
                    }
                }
            } else if len == 64 {
                if let Some(k) = giai_ma_hex_32(&exe[i..j]) {
                    if xac_nhan(k) {
                        return Ok(Some(k));
                    }
                }
            } else if len == 66 && exe[i] == b'0' && (exe[i + 1] == b'x' || exe[i + 1] == b'X') {
                if let Some(k) = giai_ma_hex_32(&exe[i + 2..j]) {
                    if xac_nhan(k) {
                        return Ok(Some(k));
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }

    let sections = doc_pe_sections(&exe);
    let text_secs: Vec<(usize, usize, usize)> = if sections.is_empty() {
        vec![(0, 0, exe.len())]
    } else {
        sections
            .iter()
            .filter(|s| s.name.eq_ignore_ascii_case(".text"))
            .map(|s| (s.rva, s.raw_ptr, s.raw_sz))
            .collect()
    };

    // Bước 2: Quét mẫu lệnh dựng khóa x86-64 trong .text:
    //   2a. `mov dword ptr [mem], imm32` (C7 ...) × 8 (mẫu phổ biến nhất của UE4/UE5)
    //   2b. `mov r32, imm32` (B8..BF / 41 B8..BF) × 8
    //   2c. `mov r64, imm64` (48/49 B8..BF) × 4
    bao(&format!("Bước 2/4: quét lệnh mov imm32/imm64 trong {ten_exe}..."));
    for &(_, off, len) in &text_secs {
        let seg = &exe[off..off + len];
        let mut imm32_mem: Vec<(usize, [u8; 4])> = Vec::new();
        let mut imm32_reg: Vec<(usize, [u8; 4])> = Vec::new();
        let mut imm64_reg: Vec<(usize, [u8; 8])> = Vec::new();
        let mut p = 0usize;
        while p + 6 <= seg.len() {
            // 2a: C7 [modrm] [sib?] [disp?] <imm32>
            let c7_pos = if seg[p] == 0xC7 {
                Some(p)
            } else if seg[p] == 0x41 && p + 7 <= seg.len() && seg[p + 1] == 0xC7 {
                Some(p + 1)
            } else {
                None
            };
            if let Some(cp) = c7_pos {
                let modrm = seg[cp + 1];
                let imm_off = if modrm == 0x44 && cp + 7 <= seg.len() && seg[cp + 2] == 0x24 {
                    Some(cp + 4) // C7 44 24 disp8 imm32
                } else if modrm == 0x84 && cp + 10 <= seg.len() && seg[cp + 2] == 0x24 {
                    Some(cp + 7) // C7 84 24 disp32 imm32
                } else if modrm == 0x04 && cp + 6 <= seg.len() && seg[cp + 2] == 0x24 {
                    Some(cp + 3) // C7 04 24 imm32
                } else if (0x40..=0x47).contains(&modrm) && modrm != 0x44 && cp + 6 <= seg.len() {
                    Some(cp + 3) // C7 40..47 disp8 imm32
                } else if (0x80..=0x87).contains(&modrm) && modrm != 0x84 && cp + 9 <= seg.len() {
                    Some(cp + 6) // C7 80..87 disp32 imm32
                } else if (0x00..=0x07).contains(&modrm) && modrm != 0x04 && modrm != 0x05 {
                    Some(cp + 2) // C7 00..07 imm32
                } else {
                    None
                };
                if let Some(io) = imm_off {
                    if io + 4 <= seg.len() {
                        let b4: [u8; 4] = seg[io..io + 4].try_into().unwrap();
                        if b4 != [0, 0, 0, 0] && b4 != [0xFF, 0xFF, 0xFF, 0xFF] {
                            imm32_mem.push((p, b4));
                        }
                        p = io + 4;
                        continue;
                    }
                }
            }
            // 2c: (48|49) B8..BF <imm64>
            if p + 10 <= seg.len()
                && (seg[p] == 0x48 || seg[p] == 0x49)
                && (0xB8..=0xBF).contains(&seg[p + 1])
            {
                let v: [u8; 8] = seg[p + 2..p + 10].try_into().unwrap();
                imm64_reg.push((p, v));
                p += 10;
                continue;
            }
            // 2b: [41] B8..BF <imm32>
            if (0xB8..=0xBF).contains(&seg[p]) {
                let b4: [u8; 4] = seg[p + 1..p + 5].try_into().unwrap();
                if b4 != [0, 0, 0, 0] && b4 != [0xFF, 0xFF, 0xFF, 0xFF] {
                    imm32_reg.push((p, b4));
                }
                p += 5;
                continue;
            }
            if seg[p] == 0x41 && (0xB8..=0xBF).contains(&seg[p + 1]) {
                let b4: [u8; 4] = seg[p + 2..p + 6].try_into().unwrap();
                if b4 != [0, 0, 0, 0] && b4 != [0xFF, 0xFF, 0xFF, 0xFF] {
                    imm32_reg.push((p, b4));
                }
                p += 6;
                continue;
            }
            p += 1;
        }
        if let Some(k) = thu_chuoi_imm32(&imm32_mem, 160, &xac_nhan) {
            return Ok(Some(k));
        }
        if let Some(k) = thu_chuoi_imm32(&imm32_reg, 160, &xac_nhan) {
            return Ok(Some(k));
        }
        if imm64_reg.len() >= 4 {
            for w in imm64_reg.windows(4) {
                if w[3].0 - w[0].0 <= 128 {
                    let mut k = [0u8; 32];
                    k[0..8].copy_from_slice(&w[0].1);
                    k[8..16].copy_from_slice(&w[1].1);
                    k[16..24].copy_from_slice(&w[2].1);
                    k[24..32].copy_from_slice(&w[3].1);
                    if do_da_dang_byte(&k) >= 18 && xac_nhan(k) {
                        return Ok(Some(k));
                    }
                }
            }
        }
    }

    // Bước 3: Quét cặp lệnh SSE2 `movups/movaps/movdqa/movdqu xmm, [rip+disp32]` (tải 2 nửa 16 byte từ .rdata)
    if !sections.is_empty() {
        bao(&format!("Bước 3/4: quét cặp lệnh SSE2 XMM trong {ten_exe}..."));
        for &(text_rva, off, len) in &text_secs {
            let seg = &exe[off..off + len];
            let mut xmm_loads: Vec<(usize, [u8; 16])> = Vec::new();
            let mut p = 0usize;
            while p + 8 <= seg.len() {
                let (next_off, disp_off) = if seg[p] == 0x0F
                    && (seg[p + 1] == 0x10 || seg[p + 1] == 0x28)
                    && (seg[p + 2] & 0xC7) == 0x05
                {
                    (p + 7, p + 3)
                } else if (seg[p] == 0x66 || seg[p] == 0xF3)
                    && seg[p + 1] == 0x0F
                    && seg[p + 2] == 0x6F
                    && (seg[p + 3] & 0xC7) == 0x05
                {
                    (p + 8, p + 4)
                } else if (seg[p] == 0x44 || seg[p] == 0x40)
                    && seg[p + 1] == 0x0F
                    && (seg[p + 2] == 0x10 || seg[p + 2] == 0x28)
                    && (seg[p + 3] & 0xC7) == 0x05
                {
                    (p + 8, p + 4)
                } else {
                    p += 1;
                    continue;
                };
                let disp = i32::from_le_bytes(seg[disp_off..disp_off + 4].try_into().unwrap());
                let next_rva = (text_rva + next_off) as i64;
                if let Ok(target_rva) = usize::try_from(next_rva + disp as i64) {
                    if let Some(foff) = rva_sang_file(&sections, target_rva) {
                        if foff + 16 <= exe.len() {
                            let h: [u8; 16] = exe[foff..foff + 16].try_into().unwrap();
                            // Bỏ qua hằng số toàn 0 hoặc lặp đơn giản
                            if h != [0u8; 16] {
                                xmm_loads.push((p, h));
                            }
                        }
                    }
                }
                p = next_off;
            }
            for w in xmm_loads.windows(2) {
                if w[1].0 - w[0].0 <= 80 {
                    let mut k1 = [0u8; 32];
                    k1[0..16].copy_from_slice(&w[0].1);
                    k1[16..32].copy_from_slice(&w[1].1);
                    if do_da_dang_byte(&k1) >= 18 && xac_nhan(k1) {
                        return Ok(Some(k1));
                    }
                    let mut k2 = [0u8; 32];
                    k2[0..16].copy_from_slice(&w[1].1);
                    k2[16..32].copy_from_slice(&w[0].1);
                    if do_da_dang_byte(&k2) >= 18 && xac_nhan(k2) {
                        return Ok(Some(k2));
                    }
                }
            }
        }
    }

    // Bước 4: Quét các khối 32-byte entropy cao căn lề 4 byte trong .rdata / .data (và các section còn lại)
    let mut data_ranges: Vec<(String, usize, usize)> = if sections.is_empty() {
        vec![("toàn bộ".into(), 0, exe.len())]
    } else {
        let mut r: Vec<_> = sections
            .into_iter()
            .filter(|s| {
                !s.name.eq_ignore_ascii_case(".rsrc") && !s.name.eq_ignore_ascii_case(".reloc")
            })
            .map(|s| (s.name, s.raw_ptr, s.raw_sz))
            .collect();
        r.sort_by_key(|(n, _, _)| match n.to_lowercase().as_str() {
            ".rdata" => 0,
            ".data" => 1,
            ".text" => 2,
            _ => 3,
        });
        r
    };

    for (ten_sec, off, len) in data_ranges.drain(..) {
        bao(&format!(
            "Bước 4/4: quét vùng {ten_sec} ({:.1} MB) trong {ten_exe}...",
            len as f64 / (1024.0 * 1024.0)
        ));
        let seg = &exe[off..off + len];
        let mut p = 0usize;
        while p + 32 <= seg.len() {
            let w: &[u8; 32] = seg[p..p + 32].try_into().unwrap();
            if do_da_dang_byte(w) >= 22 && xac_nhan(*w) {
                return Ok(Some(*w));
            }
            p += 4;
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unreal_pak::GhiPak;
    use aes::cipher::BlockEncrypt;

    fn tao_pak_ma_hoa(khoa: &[u8; 32]) -> tempfile::NamedTempFile {
        let mut g = GhiPak::moi(8, 5).unwrap();
        g.tep.insert(
            "Game/Content/Localization/Game/en/Game.locres".into(),
            b"xin chao".to_vec(),
        );
        let mut b = g.dong_goi().unwrap();
        // Mã hóa chỉ mục theo chuẩn pak v8 (giống test trong unreal_pak.rs)
        let chan = b.len() - 221;
        b[chan + 16] = 1; // ma_hoa = true
        let vt = u64::from_le_bytes(b[chan + 25..chan + 33].try_into().unwrap()) as usize;
        let co = u64::from_le_bytes(b[chan + 33..chan + 41].try_into().unwrap()) as usize;
        let pad = (16 - co % 16) % 16;
        let mut chi = b[vt..vt + co].to_vec();
        chi.resize(co + pad, 0);
        let c = Aes256::new_from_slice(khoa).unwrap();
        for khoi in chi.chunks_exact_mut(16) {
            c.encrypt_block(GenericArray::from_mut_slice(khoi));
        }
        let duoi = b[vt + co..].to_vec();
        b.truncate(vt);
        b.extend(&chi);
        b.extend(&duoi);
        let chan_moi = b.len() - 221;
        b[chan_moi + 33..chan_moi + 41].copy_from_slice(&(chi.len() as u64).to_le_bytes());

        let f = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(f.path(), &b).unwrap();
        f
    }

    #[test]
    fn tim_duoc_khoa_aes_tu_exe_gia_lap() {
        let khoa: [u8; 32] = [
            0x7A, 0x19, 0xC4, 0x83, 0x05, 0xE2, 0x61, 0xB8, 0x4D, 0xF0, 0x2A, 0x97, 0x3C, 0x55,
            0xD1, 0x0E, 0x88, 0x43, 0xBA, 0x1F, 0x69, 0xCC, 0x72, 0x04, 0x9E, 0x5B, 0xE7, 0x31,
            0xA0, 0x26, 0xF4, 0x6D,
        ];
        let pak = tao_pak_ma_hoa(&khoa);

        // Trường hợp 1: khóa nằm dạng chuỗi Hex trong exe
        let exe_hex = tempfile::NamedTempFile::new().unwrap();
        let mut buf = vec![0u8; 512];
        buf.extend_from_slice(dinh_dang_khoa(&khoa).as_bytes());
        buf.extend_from_slice(&[0u8; 512]);
        std::fs::write(exe_hex.path(), &buf).unwrap();
        let kq = tim_khoa_aes_trong_exe(exe_hex.path(), pak.path(), &|_| {}).unwrap();
        assert_eq!(kq, Some(khoa));

        // Trường hợp 2: khóa nằm dạng nhị phân thô 32 byte căn lề 4 byte
        let exe_bin = tempfile::NamedTempFile::new().unwrap();
        let mut buf2 = vec![0u8; 1024];
        buf2.extend_from_slice(&khoa);
        buf2.extend_from_slice(&[0u8; 1024]);
        std::fs::write(exe_bin.path(), &buf2).unwrap();
        let kq2 = tim_khoa_aes_trong_exe(exe_bin.path(), pak.path(), &|_| {}).unwrap();
        assert_eq!(kq2, Some(khoa));

        // Trường hợp 3: khóa dựng bằng 8 lệnh `mov dword ptr [rsp+disp8], imm32` (C7 44 24 disp8 imm32)
        let exe_mov = tempfile::NamedTempFile::new().unwrap();
        let mut buf3 = vec![0x90u8; 512];
        for (idx, chunk) in khoa.chunks_exact(4).enumerate() {
            buf3.extend_from_slice(&[0xC7, 0x44, 0x24, (0x20 + idx * 4) as u8]);
            buf3.extend_from_slice(chunk);
        }
        buf3.extend_from_slice(&[0x90u8; 512]);
        std::fs::write(exe_mov.path(), &buf3).unwrap();
        let kq3 = tim_khoa_aes_trong_exe(exe_mov.path(), pak.path(), &|_| {}).unwrap();
        assert_eq!(kq3, Some(khoa));
    }
}
