//! Đọc / ghi gói Unreal Engine `.pak` (UE4 / UE5, bản 3–11).
//!
//! - Đọc: chỉ đọc phần chỉ mục ở cuối file rồi `seek` tới từng file con, nên pak hàng chục GB không cần giải nén.
//!   Hỗ trợ file con không nén, nén Zlib / Gzip / LZ4 / Zstd / Oodle, và pak mã hóa AES-256 (khi cung cấp khóa).
//! - Ghi: tạo pak mới (không nén) cùng phiên bản với pak gốc, dùng làm mod `pakchunk99-…_P.pak`.
//!   Bản 10+ ghi cả chỉ mục băm đường dẫn lẫn chỉ mục thư mục đầy đủ (giống UnrealPak / repak).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
use aes::Aes256;
use anyhow::{anyhow, bail, Context, Result};
use sha1::{Digest, Sha1};

pub const MAGIC: u32 = 0x5A6F_12E1;
pub const PHIEN_BAN_TOI_THIEU: u32 = 3;
pub const PHIEN_BAN_TOI_DA: u32 = 11;
/// Điểm gắn chuẩn của pak game UE.
pub const MOUNT_CHUAN: &str = "../../../";
const CHI_MUC_TOI_DA: u64 = 1 << 30;

#[derive(Clone, Debug, PartialEq)]
pub enum Nen {
    Khong,
    Zlib,
    Gzip,
    Lz4,
    Zstd,
    Oodle,
    Khac(String),
}

#[derive(Clone, Debug)]
pub struct MucPak {
    /// đường dẫn tương đối so với điểm gắn, dùng `/`
    pub duong: String,
    /// vị trí đầu bản ghi trong file pak
    pub vi_tri: u64,
}

#[derive(Debug)]
pub struct Pak {
    pub duong: PathBuf,
    pub phien_ban: u32,
    pub mount: String,
    pub ten_nen: Vec<String>,
    pub so_ten_nen: usize,
    pub tep: Vec<MucPak>,
    khoa: Option<[u8; 32]>,
}

/// Giải mã khóa AES-256 từ chuỗi hex (64 ký tự, có thể bắt đầu bằng `0x`) hoặc Base64 (44 ký tự).
/// Trả `Ok(None)` nếu chuỗi rỗng.
pub fn doc_khoa_aes(s: &str) -> Result<Option<[u8; 32]>> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let hex = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut ra = [0u8; 32];
        for i in 0..32 {
            ra[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
                .map_err(|_| anyhow!("khóa AES hex không hợp lệ"))?;
        }
        return Ok(Some(ra));
    }
    // thử giải mã Base64 chuẩn (32 byte)
    if let Some(b) = giai_ma_base64(s) {
        if b.len() == 32 {
            let mut ra = [0u8; 32];
            ra.copy_from_slice(&b);
            return Ok(Some(ra));
        }
    }
    bail!("khóa AES phải gồm 64 ký tự hex (vd 0x...) hoặc Base64 dài 32 byte")
}

fn giai_ma_base64(s: &str) -> Option<Vec<u8>> {
    let mut ra = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in s.bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            ra.push((buf >> bits) as u8);
        }
    }
    Some(ra)
}

fn giai_ma_aes(khoa: &[u8; 32], du_lieu: &mut [u8]) {
    let c = Aes256::new(GenericArray::from_slice(khoa));
    for khoi in du_lieu.chunks_exact_mut(16) {
        c.decrypt_block(GenericArray::from_mut_slice(khoi));
    }
}

fn can_16(n: u64) -> u64 {
    (n + 15) & !15
}

struct Doc<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Doc<'a> {
    fn lay(&mut self, n: usize) -> Result<&'a [u8]> {
        let r = self
            .b
            .get(self.p..self.p.checked_add(n).ok_or_else(|| anyhow!("pak bị cụt"))?)
            .ok_or_else(|| anyhow!("chỉ mục pak bị cụt"))?;
        self.p += n;
        Ok(r)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.lay(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.lay(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.lay(8)?.try_into().unwrap()))
    }
    fn fstr(&mut self) -> Result<String> {
        let n = self.i32()?;
        if n == 0 {
            return Ok(String::new());
        }
        if n < 0 {
            let so = n.unsigned_abs() as usize;
            let b = self.lay(so * 2)?;
            let u: Vec<u16> = b
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let u = u.strip_suffix(&[0]).unwrap_or(&u);
            Ok(String::from_utf16_lossy(u))
        } else {
            let b = self.lay(n as usize)?;
            let b = b.strip_suffix(&[0]).unwrap_or(b);
            Ok(String::from_utf8_lossy(b).into_owned())
        }
    }
}

fn ghi_fstr(ra: &mut Vec<u8>, s: &str) {
    if s.is_ascii() {
        ra.extend(((s.len() + 1) as i32).to_le_bytes());
        ra.extend(s.as_bytes());
        ra.push(0);
    } else {
        let u: Vec<u16> = s.encode_utf16().collect();
        ra.extend((-((u.len() + 1) as i32)).to_le_bytes());
        for c in u {
            ra.extend(c.to_le_bytes());
        }
        ra.extend([0, 0]);
    }
}

pub fn sha1(b: &[u8]) -> [u8; 20] {
    let mut h = Sha1::new();
    h.update(b);
    h.finalize().into()
}

/// Đoạn cuối (chân) của pak đã phân tích.
struct Chan {
    phien_ban: u32,
    ma_hoa: bool,
    dong_bang: bool,
    vi_tri_chi_muc: u64,
    co_chi_muc: u64,
    ten_nen: Vec<String>,
}

/// Pak bản 8A (UE 4.22, vd Remnant): chân pak có 4 tên nén (4×32 byte) và mục nén trong mỗi bản ghi dài 1 byte (u8) thay vì 4 byte (u32).
fn la_v8a(phien_ban: u32, so_ten_nen: usize) -> bool {
    phien_ban == 8 && so_ten_nen == 4
}

fn duoi_chan_hop_le(v: u32, duoi: usize) -> bool {
    match v {
        1..=7 => duoi == 0,
        8 => duoi == 128 || duoi == 160,
        9 => duoi == 161,
        10..=11 => duoi == 160,
        _ => false,
    }
}

fn doc_chan(f: &mut File) -> Result<Chan> {
    let dai = f.metadata()?.len();
    let n = dai.min(400) as usize;
    f.seek(SeekFrom::Start(dai - n as u64))?;
    let mut b = vec![0u8; n];
    f.read_exact(&mut b)?;
    let mg = MAGIC.to_le_bytes();
    // lấy lần xuất hiện cuối cùng mà phiên bản và độ dài đuôi khớp chuẩn Unreal
    let mut vt = None;
    for p in (0..=n.saturating_sub(44)).rev() {
        if b[p..p + 4] == mg {
            let v = u32::from_le_bytes(b[p + 4..p + 8].try_into().unwrap());
            let duoi = n - (p + 44);
            if duoi_chan_hop_le(v, duoi) {
                vt = Some(p);
                break;
            }
        }
    }
    let p = vt.ok_or_else(|| anyhow!("không phải file .pak của Unreal (không thấy dấu hiệu cuối file)"))?;
    let phien_ban = u32::from_le_bytes(b[p + 4..p + 8].try_into().unwrap());
    if phien_ban < PHIEN_BAN_TOI_THIEU {
        bail!("pak phiên bản {phien_ban} quá cũ, chưa hỗ trợ");
    }
    if phien_ban > PHIEN_BAN_TOI_DA {
        bail!("pak phiên bản {phien_ban} mới hơn bản app hỗ trợ (tối đa {PHIEN_BAN_TOI_DA})");
    }
    let vi_tri_chi_muc = u64::from_le_bytes(b[p + 8..p + 16].try_into().unwrap());
    let co_chi_muc = u64::from_le_bytes(b[p + 16..p + 24].try_into().unwrap());
    let ma_hoa = phien_ban >= 4 && p >= 1 && b[p - 1] != 0;
    let mut sau = &b[p + 44..];
    let mut dong_bang = false;
    if phien_ban == 9 && !sau.is_empty() {
        dong_bang = sau[0] != 0;
        sau = &sau[1..];
    }
    let mut ten_nen = Vec::new();
    if phien_ban >= 8 {
        for c in sau.chunks_exact(32) {
            let t: String = c.iter().take_while(|&&x| x != 0).map(|&x| x as char).collect();
            ten_nen.push(t);
        }
    }
    Ok(Chan {
        phien_ban,
        ma_hoa,
        dong_bang,
        vi_tri_chi_muc,
        co_chi_muc,
        ten_nen,
    })
}

/// Vị trí bản ghi theo kiểu "mã hóa gọn" (pak 10+).
fn vi_tri_ma_hoa_gon(b: &[u8], vt: usize) -> Result<u64> {
    let mut r = Doc { b, p: vt };
    let bits = r.u32()?;
    if bits & 0x3f == 0x3f {
        r.u32()?;
    }
    if bits & (1 << 31) != 0 {
        Ok(r.u32()? as u64)
    } else {
        r.u64()
    }
}

/// Bản ghi không mã hóa gọn (kiểu cũ), trả về vị trí dữ liệu.
fn bo_qua_ban_ghi(r: &mut Doc, nen_u8: bool) -> Result<u64> {
    let vt = r.u64()?;
    r.u64()?;
    r.u64()?;
    let nen = if nen_u8 { r.u8()? as u32 } else { r.u32()? };
    r.lay(20)?;
    if nen != 0 {
        let n = r.u32()? as usize;
        r.lay(n.checked_mul(16).ok_or_else(|| anyhow!("pak lỗi"))?)?;
    }
    r.u8()?;
    r.u32()?;
    Ok(vt)
}

impl Pak {
    pub fn mo(duong: &Path) -> Result<Pak> {
        Self::mo_voi_khoa(duong, None)
    }

    /// Đọc 16 byte đầu tiên của chỉ mục `.pak` bị mã hóa (dùng để kiểm chứng nhanh khóa AES-256).
    /// Trả về `Ok(None)` nếu `.pak` không mã hóa chỉ mục.
    pub fn khoi_chi_muc_ma_hoa(duong: &Path) -> Result<Option<[u8; 16]>> {
        let mut f = File::open(duong).with_context(|| format!("mở {}", duong.display()))?;
        let c = doc_chan(&mut f)?;
        if !c.ma_hoa {
            return Ok(None);
        }
        if c.co_chi_muc < 16 || c.co_chi_muc > CHI_MUC_TOI_DA {
            bail!("chỉ mục pak có kích thước lạ ({})", c.co_chi_muc);
        }
        f.seek(SeekFrom::Start(c.vi_tri_chi_muc))?;
        let mut khoi = [0u8; 16];
        f.read_exact(&mut khoi).context("đọc khối đầu chỉ mục pak")?;
        Ok(Some(khoi))
    }

    pub fn mo_voi_khoa(duong: &Path, khoa: Option<[u8; 32]>) -> Result<Pak> {
        let mut f = File::open(duong).with_context(|| format!("mở {}", duong.display()))?;
        let c = doc_chan(&mut f)?;
        if c.ma_hoa && khoa.is_none() {
            bail!("pak mã hóa chỉ mục (cần khóa AES 64 ký tự hex)");
        }
        if c.dong_bang {
            bail!("pak dùng chỉ mục đóng băng (frozen), chưa hỗ trợ");
        }
        if c.co_chi_muc == 0 || c.co_chi_muc > CHI_MUC_TOI_DA {
            bail!("chỉ mục pak có kích thước lạ ({})", c.co_chi_muc);
        }
        f.seek(SeekFrom::Start(c.vi_tri_chi_muc))?;
        let mut b = vec![0u8; c.co_chi_muc as usize];
        f.read_exact(&mut b).context("đọc chỉ mục pak")?;
        if c.ma_hoa {
            if let Some(k) = &khoa {
                giai_ma_aes(k, &mut b);
            }
        }
        let mut r = Doc { b: &b, p: 0 };
        let mount = r.fstr().with_context(|| {
            if c.ma_hoa {
                "giải mã chỉ mục pak thất bại (có thể sai khóa AES)"
            } else {
                "đọc điểm gắn chỉ mục pak"
            }
        })?;
        let so = r.i32()?;
        if so < 0 {
            bail!(
                "chỉ mục pak lỗi{}",
                if c.ma_hoa { " (có thể sai khóa AES)" } else { "" }
            );
        }
        let nen_u8 = la_v8a(c.phien_ban, c.ten_nen.len());
        let mut tep = Vec::new();
        if c.phien_ban < 10 {
            for _ in 0..so {
                let duong = r.fstr()?;
                let vi_tri = bo_qua_ban_ghi(&mut r, nen_u8)?;
                tep.push(MucPak { duong, vi_tri });
            }
        } else {
            r.u64()?; // hạt giống băm
            let co_phi = r.u32()? != 0;
            if co_phi {
                r.lay(8 + 8 + 20)?;
            }
            let co_fdi = r.u32()? != 0;
            if !co_fdi {
                bail!("pak 10+ không có chỉ mục thư mục đầy đủ, không biết tên file bên trong");
            }
            let fdi_vt = r.u64()?;
            let fdi_dai = r.u64()?;
            r.lay(20)?;
            let n_gon = r.u32()? as usize;
            let gon = r.lay(n_gon)?;
            let n_khac = r.u32().unwrap_or(0) as usize;
            let mut khac = Vec::with_capacity(n_khac);
            for _ in 0..n_khac {
                khac.push(bo_qua_ban_ghi(&mut r, false)?);
            }
            if fdi_dai == 0 || fdi_dai > CHI_MUC_TOI_DA {
                bail!("chỉ mục thư mục pak có kích thước lạ");
            }
            f.seek(SeekFrom::Start(fdi_vt))?;
            let mut fb = vec![0u8; fdi_dai as usize];
            f.read_exact(&mut fb).context("đọc chỉ mục thư mục pak")?;
            if c.ma_hoa {
                if let Some(k) = &khoa {
                    giai_ma_aes(k, &mut fb);
                }
            }
            let mut d = Doc { b: &fb, p: 0 };
            let so_thu_muc = d.i32()?;
            for _ in 0..so_thu_muc {
                let thu_muc = d.fstr()?;
                let thu_muc = thu_muc.trim_start_matches('/');
                let so_file = d.i32()?;
                for _ in 0..so_file {
                    let ten = d.fstr()?;
                    let loc = d.i32()?;
                    if loc == i32::MIN {
                        continue;
                    }
                    let vi_tri = if loc >= 0 {
                        vi_tri_ma_hoa_gon(gon, loc as usize)?
                    } else {
                        *khac
                            .get((-(loc as i64) - 1) as usize)
                            .ok_or_else(|| anyhow!("chỉ mục pak trỏ ra ngoài"))?
                    };
                    tep.push(MucPak {
                        duong: format!("{thu_muc}{ten}"),
                        vi_tri,
                    });
                }
            }
        }
        Ok(Pak {
            duong: duong.to_path_buf(),
            phien_ban: c.phien_ban,
            mount,
            so_ten_nen: c.ten_nen.len(),
            ten_nen: c.ten_nen,
            tep,
            khoa,
        })
    }

    /// Đường dẫn đầy đủ (gồm điểm gắn) của mục.
    pub fn day_du(&self, m: &MucPak) -> String {
        format!("{}{}", self.mount, m.duong)
    }

    fn kieu_nen(&self, so: u32) -> Nen {
        if so == 0 {
            return Nen::Khong;
        }
        let ten = if self.phien_ban >= 8 {
            self.ten_nen
                .get(so as usize - 1)
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default()
        } else {
            match so {
                1 => "zlib".into(),
                2 => "gzip".into(),
                4 => "oodle".into(),
                _ => format!("#{so}"),
            }
        };
        match ten.as_str() {
            "zlib" => Nen::Zlib,
            "gzip" => Nen::Gzip,
            "lz4" => Nen::Lz4,
            "zstd" => Nen::Zstd,
            "oodle" => Nen::Oodle,
            _ => Nen::Khac(ten),
        }
    }

    /// Đọc nội dung (đã giải nén / giải mã) của một file con.
    pub fn doc(&self, m: &MucPak) -> Result<Vec<u8>> {
        let mut f = File::open(&self.duong)?;
        f.seek(SeekFrom::Start(m.vi_tri))?;
        let mut h24 = [0u8; 24];
        f.read_exact(&mut h24)?;
        let _vt = u64::from_le_bytes(h24[0..8].try_into().unwrap());
        let nen_dai = u64::from_le_bytes(h24[8..16].try_into().unwrap());
        let goc_dai = u64::from_le_bytes(h24[16..24].try_into().unwrap());
        let so_nen = if la_v8a(self.phien_ban, self.so_ten_nen) {
            let mut b1 = [0u8; 1];
            f.read_exact(&mut b1)?;
            b1[0] as u32
        } else {
            let mut b4 = [0u8; 4];
            f.read_exact(&mut b4)?;
            u32::from_le_bytes(b4)
        };
        let mut hs = [0u8; 20];
        f.read_exact(&mut hs)?;
        let mut khoi: Vec<(u64, u64)> = Vec::new();
        if so_nen != 0 {
            let mut n4 = [0u8; 4];
            f.read_exact(&mut n4)?;
            let n = u32::from_le_bytes(n4) as usize;
            if n > 1 << 20 {
                bail!("file con có quá nhiều khối nén");
            }
            let mut kb = vec![0u8; n * 16];
            f.read_exact(&mut kb)?;
            for c in kb.chunks_exact(16) {
                khoi.push((
                    u64::from_le_bytes(c[0..8].try_into().unwrap()),
                    u64::from_le_bytes(c[8..16].try_into().unwrap()),
                ));
            }
        }
        let mut t = [0u8; 5];
        f.read_exact(&mut t)?;
        let ma_hoa = t[0] & 1 != 0;
        if ma_hoa && self.khoa.is_none() {
            bail!("file con bị mã hóa (cần khóa AES 64 ký tự hex)");
        }
        let co_khoi = u32::from_le_bytes(t[1..5].try_into().unwrap()) as u64;
        let dau_du_lieu = f.stream_position()?;
        match self.kieu_nen(so_nen) {
            Nen::Khong => {
                if goc_dai > (1 << 31) {
                    bail!("file con quá lớn ({goc_dai} byte)");
                }
                let doc_dai = if ma_hoa { can_16(goc_dai) } else { goc_dai } as usize;
                let mut v = vec![0u8; doc_dai];
                f.read_exact(&mut v)?;
                if ma_hoa {
                    if let Some(k) = &self.khoa {
                        giai_ma_aes(k, &mut v);
                    }
                    v.truncate(goc_dai as usize);
                }
                Ok(v)
            }
            Nen::Khac(ten) => bail!(
                "file con nén bằng thuật toán chưa hỗ trợ ({ten})"
            ),
            k => {
                if goc_dai > (1 << 31) {
                    bail!("file con quá lớn ({goc_dai} byte)");
                }
                let mut ra = Vec::with_capacity(goc_dai as usize);
                if khoi.is_empty() {
                    if self.phien_ban >= 5 {
                        khoi.push((dau_du_lieu - m.vi_tri, dau_du_lieu - m.vi_tri + nen_dai));
                    } else {
                        khoi.push((dau_du_lieu, dau_du_lieu + nen_dai));
                    }
                }
                let so_khoi = khoi.len();
                for (chi_so, (a, z)) in khoi.into_iter().enumerate() {
                    // pak 5+: vị trí khối tính từ đầu bản ghi; cũ hơn: từ đầu file
                    let (a, z) = if self.phien_ban >= 5 {
                        (m.vi_tri + a, m.vi_tri + z)
                    } else {
                        (a, z)
                    };
                    if z < a || z - a > (1 << 28) {
                        bail!("khối nén lỗi");
                    }
                    let dai_that = (z - a) as usize;
                    let doc_dai = if ma_hoa { can_16(z - a) as usize } else { dai_that };
                    f.seek(SeekFrom::Start(a))?;
                    let mut kb = vec![0u8; doc_dai];
                    f.read_exact(&mut kb)?;
                    if ma_hoa {
                        if let Some(kh) = &self.khoa {
                            giai_ma_aes(kh, &mut kb);
                        }
                        kb.truncate(dai_that);
                    }
                    let con_lai = (goc_dai as usize).saturating_sub(ra.len());
                    let dich_khoi = if so_khoi == 1 || co_khoi == 0 || chi_so + 1 == so_khoi {
                        con_lai
                    } else {
                        (co_khoi as usize).min(con_lai)
                    };
                    match k {
                        Nen::Zlib => {
                            flate2::read::ZlibDecoder::new(&kb[..]).read_to_end(&mut ra)?;
                        }
                        Nen::Gzip => {
                            flate2::read::GzDecoder::new(&kb[..]).read_to_end(&mut ra)?;
                        }
                        Nen::Lz4 => {
                            let giai = lz4_flex::block::decompress(&kb, dich_khoi)
                                .map_err(|e| anyhow!("giải nén LZ4 lỗi: {e}"))?;
                            ra.extend_from_slice(&giai);
                        }
                        Nen::Zstd => {
                            let mut dec = ruzstd::decoding::StreamingDecoder::new(&kb[..])
                                .map_err(|e| anyhow!("giải nén Zstd lỗi: {e}"))?;
                            dec.read_to_end(&mut ra)?;
                        }
                        Nen::Oodle => {
                            let mut dem = vec![0u8; dich_khoi];
                            let mut ex = oozextract::Extractor::new();
                            let n = ex
                                .read_from_slice(&kb, &mut dem)
                                .map_err(|e| anyhow!("giải nén Oodle lỗi: {e}"))?;
                            dem.truncate(n);
                            ra.extend_from_slice(&dem);
                        }
                        Nen::Khong | Nen::Khac(_) => unreachable!(),
                    }
                }
                if ra.len() as u64 != goc_dai {
                    bail!("giải nén ra {} byte, mong đợi {goc_dai}", ra.len());
                }
                Ok(ra)
            }
        }
    }
}

// ---------------- ghi ----------------

pub struct GhiPak {
    pub phien_ban: u32,
    /// tên thuật toán nén trong chân pak (chỉ để giống pak gốc)
    pub so_ten_nen: usize,
    /// (đường dẫn so với MOUNT_CHUAN, nội dung)
    pub tep: BTreeMap<String, Vec<u8>>,
}

const FNV_GOC: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_NGUYEN: u64 = 0x0000_0100_0000_01b3;

fn fnv64_duong(duong: &str, hat: u64) -> u64 {
    let mut h = FNV_GOC.wrapping_add(hat);
    for u in duong.to_lowercase().encode_utf16() {
        for b in u.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(FNV_NGUYEN);
        }
    }
    h
}

fn tach_cha(p: &str) -> Option<(&str, &str)> {
    if p == "/" || p.is_empty() {
        return None;
    }
    let p = p.strip_suffix('/').unwrap_or(p);
    match p.rfind('/').map(|i| i + 1) {
        Some(i) => Some(p.split_at(i)),
        None => Some(("/", p)),
    }
}

impl GhiPak {
    pub fn moi(phien_ban: u32, so_ten_nen: usize) -> Result<Self> {
        if !(PHIEN_BAN_TOI_THIEU..=PHIEN_BAN_TOI_DA).contains(&phien_ban) {
            bail!("không ghi được pak phiên bản {phien_ban}");
        }
        Ok(Self {
            phien_ban,
            so_ten_nen,
            tep: BTreeMap::new(),
        })
    }

    /// Tạo toàn bộ nội dung file pak.
    pub fn dong_goi(&self) -> Result<Vec<u8>> {
        let v = self.phien_ban;
        let nen_u8 = la_v8a(v, self.so_ten_nen);
        let mut ra: Vec<u8> = Vec::new();
        // (đường dẫn, vị trí, độ dài, sha1)
        let mut muc: Vec<(&str, u64, u64, [u8; 20])> = Vec::new();
        for (d, nd) in &self.tep {
            let vt = ra.len() as u64;
            let hs = sha1(nd);
            ra.extend(0u64.to_le_bytes());
            ra.extend((nd.len() as u64).to_le_bytes());
            ra.extend((nd.len() as u64).to_le_bytes());
            if nen_u8 {
                ra.push(0);
            } else {
                ra.extend(0u32.to_le_bytes());
            }
            ra.extend(hs);
            ra.push(0);
            ra.extend(0u32.to_le_bytes());
            ra.extend(nd);
            muc.push((d.as_str(), vt, nd.len() as u64, hs));
        }
        let vt_chi_muc = ra.len() as u64;
        let mut chi_muc: Vec<u8> = Vec::new();
        ghi_fstr(&mut chi_muc, MOUNT_CHUAN);
        chi_muc.extend((muc.len() as u32).to_le_bytes());
        let mut phu: Vec<u8> = Vec::new();
        if v < 10 {
            for (d, vt, dai, hs) in &muc {
                ghi_fstr(&mut chi_muc, d);
                chi_muc.extend(vt.to_le_bytes());
                chi_muc.extend(dai.to_le_bytes());
                chi_muc.extend(dai.to_le_bytes());
                if nen_u8 {
                    chi_muc.push(0);
                } else {
                    chi_muc.extend(0u32.to_le_bytes());
                }
                chi_muc.extend(hs);
                chi_muc.push(0);
                chi_muc.extend(0u32.to_le_bytes());
            }
        } else {
            let hat = 0u64;
            let mut gon: Vec<u8> = Vec::new();
            let mut ds: Vec<(&str, u32)> = Vec::new();
            for (d, vt, dai, _) in &muc {
                ds.push((d, gon.len() as u32));
                let mut bits = 0u32;
                let f32_ = |x: u64| x <= u32::MAX as u64;
                bits |= (f32_(*dai) as u32) << 29;
                bits |= (f32_(*dai) as u32) << 30;
                bits |= (f32_(*vt) as u32) << 31;
                gon.extend(bits.to_le_bytes());
                if f32_(*vt) {
                    gon.extend((*vt as u32).to_le_bytes());
                } else {
                    gon.extend(vt.to_le_bytes());
                }
                if f32_(*dai) {
                    gon.extend((*dai as u32).to_le_bytes());
                } else {
                    gon.extend(dai.to_le_bytes());
                }
            }
            // chỉ mục băm đường dẫn
            let mut phi: Vec<u8> = Vec::new();
            phi.extend((ds.len() as u32).to_le_bytes());
            for (d, o) in &ds {
                phi.extend(fnv64_duong(d, hat).to_le_bytes());
                phi.extend(o.to_le_bytes());
            }
            phi.extend(0u32.to_le_bytes());
            // chỉ mục thư mục đầy đủ
            let mut fdi: BTreeMap<&str, BTreeMap<&str, u32>> = BTreeMap::new();
            for (d, o) in &ds {
                let mut p: &str = d;
                while let Some((cha, _)) = tach_cha(p) {
                    p = cha;
                    fdi.entry(p).or_default();
                }
                let (thu_muc, ten) = tach_cha(d).ok_or_else(|| anyhow!("đường dẫn rỗng"))?;
                fdi.entry(thu_muc).or_default().insert(ten, *o);
            }
            let mut fb: Vec<u8> = Vec::new();
            fb.extend((fdi.len() as u32).to_le_bytes());
            for (thu_muc, files) in &fdi {
                ghi_fstr(&mut fb, thu_muc);
                fb.extend((files.len() as u32).to_le_bytes());
                for (ten, o) in files {
                    ghi_fstr(&mut fb, ten);
                    fb.extend(o.to_le_bytes());
                }
            }
            let truoc_phi = chi_muc.len() as u64
                + 8
                + 4
                + 8
                + 8
                + 20
                + 4
                + 8
                + 8
                + 20
                + 4
                + gon.len() as u64
                + 4;
            let vt_phi = vt_chi_muc + truoc_phi;
            let vt_fdi = vt_phi + phi.len() as u64;
            chi_muc.extend(hat.to_le_bytes());
            chi_muc.extend(1u32.to_le_bytes());
            chi_muc.extend(vt_phi.to_le_bytes());
            chi_muc.extend((phi.len() as u64).to_le_bytes());
            chi_muc.extend(sha1(&phi));
            chi_muc.extend(1u32.to_le_bytes());
            chi_muc.extend(vt_fdi.to_le_bytes());
            chi_muc.extend((fb.len() as u64).to_le_bytes());
            chi_muc.extend(sha1(&fb));
            chi_muc.extend((gon.len() as u32).to_le_bytes());
            chi_muc.extend(&gon);
            chi_muc.extend(0u32.to_le_bytes());
            phu.extend(&phi);
            phu.extend(&fb);
        }
        ra.extend(&chi_muc);
        ra.extend(&phu);
        // chân pak
        if v >= 7 {
            ra.extend([0u8; 16]);
        }
        if v >= 4 {
            ra.push(0);
        }
        ra.extend(MAGIC.to_le_bytes());
        ra.extend(v.to_le_bytes());
        ra.extend(vt_chi_muc.to_le_bytes());
        ra.extend((chi_muc.len() as u64).to_le_bytes());
        ra.extend(sha1(&chi_muc));
        if v == 9 {
            ra.push(0);
        }
        if v >= 8 {
            let n = if self.so_ten_nen == 0 { 5 } else { self.so_ten_nen };
            for i in 0..n {
                let mut t = [0u8; 32];
                if i == 0 {
                    t[..4].copy_from_slice(b"Zlib");
                }
                ra.extend(t);
            }
        }
        Ok(ra)
    }

    pub fn ghi(&self, duong: &Path) -> Result<()> {
        let b = self.dong_goi()?;
        let tam = duong.with_extension("pak.tmp");
        let mut f = File::create(&tam).with_context(|| format!("tạo {}", tam.display()))?;
        f.write_all(&b)?;
        f.sync_all().ok();
        drop(f);
        if duong.exists() {
            std::fs::remove_file(duong)?;
        }
        std::fs::rename(&tam, duong)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::BlockEncrypt;

    fn thu(phien_ban: u32, so_ten_nen: usize) {
        let mut g = GhiPak::moi(phien_ban, so_ten_nen).unwrap();
        g.tep.insert(
            "Game/Content/Localization/Game/en/Game.locres".into(),
            b"xin chao".to_vec(),
        );
        g.tep.insert("Game/Content/Fonts/A.ufont".into(), vec![7u8; 1000]);
        g.tep.insert("Root.txt".into(), b"r".to_vec());
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.pak");
        g.ghi(&p).unwrap();
        let pak = Pak::mo(&p).unwrap();
        assert_eq!(pak.phien_ban, phien_ban);
        if phien_ban >= 8 {
            assert_eq!(pak.so_ten_nen, so_ten_nen);
        }
        assert_eq!(pak.mount, MOUNT_CHUAN);
        assert_eq!(pak.tep.len(), 3);
        for m in &pak.tep {
            let nd = pak.doc(m).unwrap();
            assert_eq!(&nd, g.tep.get(&m.duong).unwrap(), "{}", m.duong);
        }
    }

    #[test]
    fn vong_tron_cac_phien_ban() {
        for v in 3..=11 {
            thu(v, 5);
        }
        // UE 4.22 (V8A): 4 tên nén + mục nén 1 byte
        thu(8, 4);
    }

    fn thu_nen_zlib(so_ten_nen: usize) {
        use flate2::{write::ZlibEncoder, Compression};
        let v8a = so_ten_nen == 4;
        let goc: Vec<u8> = (0..300u32).flat_map(|i| i.to_le_bytes()).collect();
        let (a, b) = goc.split_at(600);
        let nen = |x: &[u8]| {
            let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
            e.write_all(x).unwrap();
            e.finish().unwrap()
        };
        let (na, nb) = (nen(a), nen(b));
        let mut f: Vec<u8> = Vec::new();
        let dau = 8 + 8 + 8 + if v8a { 1 } else { 4 } + 20 + 4 + 32 + 1 + 4;
        let rec = |f: &mut Vec<u8>, vt: u64| {
            f.extend(vt.to_le_bytes());
            f.extend(((na.len() + nb.len()) as u64).to_le_bytes());
            f.extend((goc.len() as u64).to_le_bytes());
            if v8a {
                f.push(1u8);
            } else {
                f.extend(1u32.to_le_bytes());
            }
            f.extend([0u8; 20]);
            f.extend(2u32.to_le_bytes());
            f.extend((dau as u64).to_le_bytes());
            f.extend(((dau + na.len()) as u64).to_le_bytes());
            f.extend(((dau + na.len()) as u64).to_le_bytes());
            f.extend(((dau + na.len() + nb.len()) as u64).to_le_bytes());
            f.push(0);
            f.extend(2048u32.to_le_bytes());
        };
        rec(&mut f, 0);
        f.extend(&na);
        f.extend(&nb);
        let vt_chi = f.len() as u64;
        let mut ci = Vec::new();
        ghi_fstr(&mut ci, "../../../");
        ci.extend(1u32.to_le_bytes());
        ghi_fstr(&mut ci, "a/b.bin");
        rec(&mut ci, 0);
        f.extend(&ci);
        f.extend([0u8; 16]);
        f.push(0);
        f.extend(MAGIC.to_le_bytes());
        f.extend(8u32.to_le_bytes());
        f.extend(vt_chi.to_le_bytes());
        f.extend((ci.len() as u64).to_le_bytes());
        f.extend(sha1(&ci));
        for i in 0..so_ten_nen {
            let mut t = [0u8; 32];
            if i == 0 {
                t[..4].copy_from_slice(b"Zlib");
            }
            f.extend(t);
        }
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("z.pak");
        std::fs::write(&p, &f).unwrap();
        let pak = Pak::mo(&p).unwrap();
        assert_eq!(pak.so_ten_nen, so_ten_nen);
        assert_eq!(pak.doc(&pak.tep[0]).unwrap(), goc);
    }

    #[test]
    fn doc_pak_nen_zlib() {
        thu_nen_zlib(5);
        thu_nen_zlib(4);
    }

    #[test]
    fn doc_pak_nen_lz4() {
        let goc: Vec<u8> = (0..200u32).flat_map(|i| i.to_le_bytes()).collect();
        let nen = lz4_flex::block::compress(&goc);
        let mut f: Vec<u8> = Vec::new();
        let dau = 8 + 8 + 8 + 4 + 20 + 4 + 16 + 1 + 4;
        let rec = |f: &mut Vec<u8>, vt: u64| {
            f.extend(vt.to_le_bytes());
            f.extend((nen.len() as u64).to_le_bytes());
            f.extend((goc.len() as u64).to_le_bytes());
            f.extend(1u32.to_le_bytes());
            f.extend([0u8; 20]);
            f.extend(1u32.to_le_bytes());
            f.extend((dau as u64).to_le_bytes());
            f.extend(((dau + nen.len()) as u64).to_le_bytes());
            f.push(0);
            f.extend(65536u32.to_le_bytes());
        };
        rec(&mut f, 0);
        f.extend(&nen);
        let vt_chi = f.len() as u64;
        let mut ci = Vec::new();
        ghi_fstr(&mut ci, "../../../");
        ci.extend(1u32.to_le_bytes());
        ghi_fstr(&mut ci, "a/lz4.bin");
        rec(&mut ci, 0);
        f.extend(&ci);
        f.extend([0u8; 16]);
        f.push(0);
        f.extend(MAGIC.to_le_bytes());
        f.extend(8u32.to_le_bytes());
        f.extend(vt_chi.to_le_bytes());
        f.extend((ci.len() as u64).to_le_bytes());
        f.extend(sha1(&ci));
        for i in 0..5 {
            let mut t = [0u8; 32];
            if i == 0 {
                t[..3].copy_from_slice(b"LZ4");
            }
            f.extend(t);
        }
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("lz4.pak");
        std::fs::write(&p, &f).unwrap();
        let pak = Pak::mo(&p).unwrap();
        assert_eq!(pak.doc(&pak.tep[0]).unwrap(), goc);
    }

    #[test]
    fn doc_pak_ma_hoa_aes() {
        let khoa = [0x42u8; 32];
        let ma = |du_lieu: &mut Vec<u8>| {
            let dai = can_16(du_lieu.len() as u64) as usize;
            du_lieu.resize(dai, 0);
            let c = Aes256::new(GenericArray::from_slice(&khoa));
            for khoi in du_lieu.chunks_exact_mut(16) {
                c.encrypt_block(GenericArray::from_mut_slice(khoi));
            }
        };
        let goc = b"Hello Unreal encrypted locres!".to_vec();
        let mut goc_ma = goc.clone();
        ma(&mut goc_ma);

        let mut f = Vec::new();
        let rec = |f: &mut Vec<u8>, vt: u64| {
            f.extend(vt.to_le_bytes());
            f.extend((goc.len() as u64).to_le_bytes());
            f.extend((goc.len() as u64).to_le_bytes());
            f.extend(0u32.to_le_bytes());
            f.extend(sha1(&goc));
            f.push(1); // encrypted flag
            f.extend(0u32.to_le_bytes());
        };
        rec(&mut f, 0);
        f.extend(&goc_ma);
        let vt_chi = f.len() as u64;
        let mut ci = Vec::new();
        ghi_fstr(&mut ci, "../../../");
        ci.extend(1u32.to_le_bytes());
        ghi_fstr(&mut ci, "Game/Content/Localization/Game/en/Game.locres");
        rec(&mut ci, 0);
        let mut ci_ma = ci.clone();
        ma(&mut ci_ma);
        f.extend(&ci_ma);
        f.extend([0u8; 16]);
        f.push(1); // index encrypted
        f.extend(MAGIC.to_le_bytes());
        f.extend(8u32.to_le_bytes());
        f.extend(vt_chi.to_le_bytes());
        f.extend((ci_ma.len() as u64).to_le_bytes());
        f.extend(sha1(&ci_ma));
        for _ in 0..5 {
            f.extend([0u8; 32]);
        }

        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("enc.pak");
        std::fs::write(&p, &f).unwrap();
        assert!(Pak::mo(&p).is_err());
        let hex = format!("0x{}", "42".repeat(32));
        let k = doc_khoa_aes(&hex).unwrap();
        let pak = Pak::mo_voi_khoa(&p, k).unwrap();
        assert_eq!(pak.doc(&pak.tep[0]).unwrap(), goc);
    }
}
