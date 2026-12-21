//! Đọc / vá gói Godot Engine `.pck` (Godot 3 bản 1 & Godot 4 bản 2, không mã hóa).
//!
//! - Đọc: chỉ đọc phần đầu mục lục rồi `seek` tới từng file con, không giải nén cả gói.
//! - Vá (`ghi_thay`): ghi ra file `.pck` mới bằng cách chép nguyên dữ liệu các file không đổi
//!   và thay thế nội dung + MD5 của các file đã dịch (hỗ trợ cả bản 1 và bản 2).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

pub const MAGIC: u32 = 0x4350_4447; // "GDPC"
const CO_MA_HOA_MUC_LUC: u32 = 1;
const CO_MA_HOA_FILE: u32 = 1;

#[derive(Clone, Debug)]
pub struct MucPck {
    /// đường dẫn kiểu `res://...`
    pub duong: String,
    /// vị trí tuyệt đối trong file `.pck`
    pub vi_tri: u64,
    pub kich_thuoc: u64,
    pub md5: [u8; 16],
    pub co: u32,
}

#[derive(Debug)]
pub struct Pck {
    pub duong: PathBuf,
    pub phien_ban: u32,
    pub godot: [u32; 3],
    pub co: u32,
    pub goc_du_lieu: u64,
    pub tep: Vec<MucPck>,
}

fn doc_u32(f: &mut File) -> Result<u32> {
    let mut b = [0u8; 4];
    f.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn doc_u64(f: &mut File) -> Result<u64> {
    let mut b = [0u8; 8];
    f.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn can_4(n: usize) -> usize {
    (n + 3) & !3
}

fn can_16(n: u64) -> u64 {
    (n + 15) & !15
}

impl Pck {
    pub fn mo(duong: &Path) -> Result<Pck> {
        let mut f = File::open(duong).with_context(|| format!("mở {}", duong.display()))?;
        let magic = doc_u32(&mut f)?;
        if magic != MAGIC {
            bail!("không phải file .pck của Godot (sai dấu hiệu GDPC)");
        }
        let phien_ban = doc_u32(&mut f)?;
        if phien_ban != 1 && phien_ban != 2 {
            bail!("gói Godot .pck phiên bản {phien_ban} chưa hỗ trợ (chỉ hỗ trợ bản 1 và 2)");
        }
        let godot = [doc_u32(&mut f)?, doc_u32(&mut f)?, doc_u32(&mut f)?];
        let (co, goc_du_lieu) = if phien_ban >= 2 {
            let co = doc_u32(&mut f)?;
            if co & CO_MA_HOA_MUC_LUC != 0 {
                bail!("gói Godot .pck mã hóa mục lục, chưa hỗ trợ");
            }
            (co, doc_u64(&mut f)?)
        } else {
            (0, 0)
        };
        // 16 u32 dự phòng = 64 byte
        f.seek(SeekFrom::Current(64))?;
        let so_file = doc_u32(&mut f)? as usize;
        if so_file > 2_000_000 {
            bail!("mục lục .pck có quá nhiều file ({so_file})");
        }
        let mut tep = Vec::with_capacity(so_file.min(4096));
        for _ in 0..so_file {
            let dai = doc_u32(&mut f)? as usize;
            if dai > 4096 {
                bail!("đường dẫn trong .pck quá dài ({dai})");
            }
            let mut pb = vec![0u8; dai];
            f.read_exact(&mut pb)?;
            let duong_muc = String::from_utf8_lossy(&pb)
                .trim_end_matches('\0')
                .to_string();
            let offset = doc_u64(&mut f)?;
            let kich_thuoc = doc_u64(&mut f)?;
            let mut hash = [0u8; 16];
            f.read_exact(&mut hash)?;
            let co_file = if phien_ban >= 2 { doc_u32(&mut f)? } else { 0 };
            let vi_tri = if phien_ban >= 2 {
                goc_du_lieu.saturating_add(offset)
            } else {
                offset
            };
            tep.push(MucPck {
                duong: duong_muc,
                vi_tri,
                kich_thuoc,
                md5: hash,
                co: co_file,
            });
        }
        Ok(Pck {
            duong: duong.to_path_buf(),
            phien_ban,
            godot,
            co,
            goc_du_lieu,
            tep,
        })
    }

    pub fn doc(&self, m: &MucPck) -> Result<Vec<u8>> {
        if m.co & CO_MA_HOA_FILE != 0 {
            bail!("file {} trong .pck bị mã hóa", m.duong);
        }
        if m.kich_thuoc > (1 << 30) {
            bail!("file {} trong .pck quá lớn", m.duong);
        }
        let mut f = File::open(&self.duong)?;
        f.seek(SeekFrom::Start(m.vi_tri))?;
        let mut b = vec![0u8; m.kich_thuoc as usize];
        f.read_exact(&mut b)?;
        Ok(b)
    }

    /// Ghi file `.pck` mới tại `dich`, thay nội dung các đường dẫn có trong `thay` (chép thẳng các file còn lại).
    pub fn ghi_thay(&self, dich: &Path, thay: &BTreeMap<String, Vec<u8>>) -> Result<()> {
        let mut nguon = File::open(&self.duong)?;
        let tam = dich.with_extension("pck.tmp");
        let mut ra = File::create(&tam).with_context(|| format!("tạo {}", tam.display()))?;

        // Tính kích thước phần đầu + mục lục để biết vị trí bắt đầu dữ liệu
        let mut co_dau: u64 = 4 + 4 + 12 + 64 + 4;
        if self.phien_ban >= 2 {
            co_dau += 4 + 8;
        }
        let mut cac_duong: Vec<Vec<u8>> = Vec::with_capacity(self.tep.len());
        for m in &self.tep {
            let mut pb = m.duong.as_bytes().to_vec();
            let dai = can_4(pb.len()).max(4);
            pb.resize(dai, 0);
            co_dau += 4 + dai as u64 + 8 + 8 + 16 + if self.phien_ban >= 2 { 4 } else { 0 };
            cac_duong.push(pb);
        }
        let goc_moi = can_16(co_dau);

        // Tính offset mới cho từng file
        let mut cur = goc_moi;
        let mut muc_moi: Vec<(u64, u64, [u8; 16], u32)> = Vec::with_capacity(self.tep.len());
        for m in &self.tep {
            let (dai, hash, co_f) = if let Some(nd) = thay.get(&m.duong) {
                (nd.len() as u64, md5::compute(nd).0, 0u32)
            } else {
                (m.kich_thuoc, m.md5, m.co)
            };
            let off_ghi = if self.phien_ban >= 2 {
                cur - goc_moi
            } else {
                cur
            };
            muc_moi.push((off_ghi, dai, hash, co_f));
            cur = can_16(cur + dai);
        }

        // Ghi header
        ra.write_all(&MAGIC.to_le_bytes())?;
        ra.write_all(&self.phien_ban.to_le_bytes())?;
        for g in self.godot {
            ra.write_all(&g.to_le_bytes())?;
        }
        if self.phien_ban >= 2 {
            ra.write_all(&self.co.to_le_bytes())?;
            ra.write_all(&goc_moi.to_le_bytes())?;
        }
        ra.write_all(&[0u8; 64])?;
        ra.write_all(&(self.tep.len() as u32).to_le_bytes())?;

        // Ghi bảng mục lục
        for (i, pb) in cac_duong.iter().enumerate() {
            let (off, dai, hash, co_f) = muc_moi[i];
            ra.write_all(&(pb.len() as u32).to_le_bytes())?;
            ra.write_all(pb)?;
            ra.write_all(&off.to_le_bytes())?;
            ra.write_all(&dai.to_le_bytes())?;
            ra.write_all(&hash)?;
            if self.phien_ban >= 2 {
                ra.write_all(&co_f.to_le_bytes())?;
            }
        }
        let pad_dau = (goc_moi - co_dau) as usize;
        if pad_dau > 0 {
            ra.write_all(&vec![0u8; pad_dau])?;
        }

        // Ghi dữ liệu từng file (streaming cho file gốc không đổi)
        let mut dem = vec![0u8; 65536];
        for m in &self.tep {
            let dai = if let Some(nd) = thay.get(&m.duong) {
                ra.write_all(nd)?;
                nd.len() as u64
            } else {
                nguon.seek(SeekFrom::Start(m.vi_tri))?;
                let mut con = m.kich_thuoc;
                while con > 0 {
                    let doc_n = (con as usize).min(dem.len());
                    nguon.read_exact(&mut dem[..doc_n])?;
                    ra.write_all(&dem[..doc_n])?;
                    con -= doc_n as u64;
                }
                m.kich_thuoc
            };
            let pad = (can_16(dai) - dai) as usize;
            if pad > 0 {
                ra.write_all(&vec![0u8; pad])?;
            }
        }
        ra.sync_all().ok();
        drop(ra);
        drop(nguon);
        if dich.exists() {
            std::fs::remove_file(dich)?;
        }
        std::fs::rename(&tam, dich)?;
        Ok(())
    }
}

/// Tạo file `.pck` mới từ danh sách `(đường dẫn res://..., nội dung)` — tiện cho kiểm thử.
pub fn tao_pck(duong: &Path, phien_ban: u32, tep: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    let mut co_dau: u64 = 4 + 4 + 12 + 64 + 4 + if phien_ban >= 2 { 12 } else { 0 };
    let mut cac_duong = Vec::new();
    for k in tep.keys() {
        let mut pb = k.as_bytes().to_vec();
        let dai = can_4(pb.len()).max(4);
        pb.resize(dai, 0);
        co_dau += 4 + dai as u64 + 8 + 8 + 16 + if phien_ban >= 2 { 4 } else { 0 };
        cac_duong.push((pb, k));
    }
    let goc = can_16(co_dau);
    let mut f = File::create(duong)?;
    f.write_all(&MAGIC.to_le_bytes())?;
    f.write_all(&phien_ban.to_le_bytes())?;
    for v in [4u32, 2, 0] {
        f.write_all(&v.to_le_bytes())?;
    }
    if phien_ban >= 2 {
        f.write_all(&0u32.to_le_bytes())?;
        f.write_all(&goc.to_le_bytes())?;
    }
    f.write_all(&[0u8; 64])?;
    f.write_all(&(tep.len() as u32).to_le_bytes())?;
    let mut cur = goc;
    for (pb, k) in &cac_duong {
        let nd = &tep[*k];
        let off = if phien_ban >= 2 { cur - goc } else { cur };
        f.write_all(&(pb.len() as u32).to_le_bytes())?;
        f.write_all(pb)?;
        f.write_all(&off.to_le_bytes())?;
        f.write_all(&(nd.len() as u64).to_le_bytes())?;
        f.write_all(&md5::compute(nd).0)?;
        if phien_ban >= 2 {
            f.write_all(&0u32.to_le_bytes())?;
        }
        cur = can_16(cur + nd.len() as u64);
    }
    f.write_all(&vec![0u8; (goc - co_dau) as usize])?;
    for (_, k) in &cac_duong {
        let nd = &tep[*k];
        f.write_all(nd)?;
        let pad = (can_16(nd.len() as u64) - nd.len() as u64) as usize;
        if pad > 0 {
            f.write_all(&vec![0u8; pad])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thu_phien_ban(v: u32) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("game.pck");
        let mut tep = BTreeMap::new();
        tep.insert("res://locale/en.po".into(), b"msgid \"Hello\"\nmsgstr \"Hello\"\n".to_vec());
        tep.insert("res://data/items.json".into(), b"{\"name\":\"Sword\"}".to_vec());
        tao_pck(&p, v, &tep).unwrap();

        let pck = Pck::mo(&p).unwrap();
        assert_eq!(pck.phien_ban, v);
        assert_eq!(pck.tep.len(), 2);
        assert_eq!(pck.doc(&pck.tep[1]).unwrap(), tep["res://locale/en.po"]);

        let mut thay = BTreeMap::new();
        thay.insert(
            "res://locale/en.po".into(),
            "msgid \"Hello\"\nmsgstr \"Xin chào\"\n".as_bytes().to_vec(),
        );
        let p2 = d.path().join("game_patched.pck");
        pck.ghi_thay(&p2, &thay).unwrap();

        let pck2 = Pck::mo(&p2).unwrap();
        assert_eq!(pck2.tep.len(), 2);
        for m in &pck2.tep {
            let nd = pck2.doc(m).unwrap();
            if m.duong == "res://locale/en.po" {
                assert_eq!(nd, thay["res://locale/en.po"]);
            } else {
                assert_eq!(nd, tep["res://data/items.json"]);
            }
        }
    }

    #[test]
    fn vong_tron_godot_v1_va_v2() {
        thu_phien_ban(1);
        thu_phien_ban(2);
    }
}
