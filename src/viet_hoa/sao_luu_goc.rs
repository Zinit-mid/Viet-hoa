//! Sao lưu file gốc khi Việt hóa thẳng vào thư mục game (RPG Maker, Ren'Py...) và gỡ trả lại.
//!
//! Mọi thứ nằm trong `<thư mục game>\_viet_hoa_goc\`:
//!   - `viet_hoa.json`: danh sách file đã thay (có bản gốc ở đây), file / thư mục app tạo mới.
//!   - bản gốc của file bị thay, giữ nguyên đường dẫn tương đối.
//!
//! Danh sách được ghi TRƯỚC khi ghi file vào game, nên dù app tắt giữa chừng vẫn gỡ được.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

pub const THU_MUC: &str = "_viet_hoa_goc";
const DANH_SACH: &str = "viet_hoa.json";

/// Font Việt (SIL OFL) chép vào game khi cài.
pub const FONT_VIET: &[u8] = include_bytes!("../../assets/fonts/BeVietnamPro-Regular.ttf");
pub const TEN_FONT_VIET: &str = "BeVietnamPro-Regular.ttf";
pub const GIAY_PHEP_FONT: &[u8] = include_bytes!("../../assets/fonts/OFL.txt");

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
struct DanhSach {
    engine: String,
    /// file của game đã bị thay (bản gốc nằm trong THU_MUC)
    thay: Vec<String>,
    /// file app tạo mới (gỡ = xóa)
    tao: Vec<String>,
    /// thư mục app tạo mới (gỡ = xóa cả thư mục, kể cả file game tự sinh trong đó)
    #[serde(default)]
    thu_muc_tao: Vec<String>,
}

pub struct SaoLuu {
    goc: PathBuf,
    ds: DanhSach,
}

/// "www/data/Map001.json" → đường dẫn thật dưới `goc`.
pub fn noi(goc: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(goc.to_path_buf(), |p, x| p.join(x))
}

fn duong_ds(goc: &Path) -> PathBuf {
    goc.join(THU_MUC).join(DANH_SACH)
}

fn doc_ds(goc: &Path) -> Result<Option<DanhSach>> {
    match fs::read(duong_ds(goc)) {
        Ok(b) => Ok(Some(
            serde_json::from_slice(&b).context("đọc _viet_hoa_goc\\viet_hoa.json")?,
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Game đang có bản Việt hóa do app cài.
pub fn da_cai(goc: &Path) -> bool {
    matches!(doc_ds(goc), Ok(Some(d)) if !d.thay.is_empty() || !d.tao.is_empty())
}

impl SaoLuu {
    pub fn mo(goc: &Path, engine: &str) -> Result<Self> {
        let ds = doc_ds(goc)?.unwrap_or_else(|| DanhSach {
            engine: engine.to_string(),
            ..Default::default()
        });
        if !ds.engine.is_empty() && ds.engine != engine {
            bail!(
                "thư mục game có bản cài của loại khác ({}), gỡ bản đó trước",
                ds.engine
            );
        }
        Ok(Self {
            goc: goc.to_path_buf(),
            ds,
        })
    }

    fn luu(&self) -> Result<()> {
        let b = serde_json::to_vec_pretty(&self.ds)?;
        crate::duong_dan::ghi_file(&duong_ds(&self.goc), &b)?;
        Ok(())
    }

    /// File gốc để đọc (bản sao lưu nếu đã thay). None nếu file do app tạo.
    pub fn ban_goc(&self, rel: &str) -> Option<PathBuf> {
        if self.ds.thay.iter().any(|x| x == rel) {
            Some(noi(&self.goc.join(THU_MUC), rel))
        } else if self.ds.tao.iter().any(|x| x == rel) {
            None
        } else {
            Some(noi(&self.goc, rel))
        }
    }

    /// Đọc bản gốc của file (chưa Việt hóa).
    pub fn doc_goc(&self, rel: &str) -> Result<Vec<u8>> {
        let p = self
            .ban_goc(rel)
            .with_context(|| format!("{rel} do app tạo, không có bản gốc"))?;
        fs::read(&p).with_context(|| format!("đọc {}", p.display()))
    }

    /// Ghi file vào game: lần đầu thì sao lưu bản gốc (hoặc ghi nhận là file mới).
    pub fn ghi(&mut self, rel: &str, noi_dung: &[u8]) -> Result<()> {
        let dich = noi(&self.goc, rel);
        let biet = self.ds.thay.iter().chain(&self.ds.tao).any(|x| x == rel);
        if !biet {
            if dich.is_file() {
                let bk = noi(&self.goc.join(THU_MUC), rel);
                if let Some(c) = bk.parent() {
                    fs::create_dir_all(c)?;
                }
                fs::copy(&dich, &bk).with_context(|| format!("sao lưu {rel}"))?;
                self.ds.thay.push(rel.to_string());
            } else {
                self.ds.tao.push(rel.to_string());
            }
            self.luu()?;
        }
        crate::duong_dan::ghi_file(&dich, noi_dung).with_context(|| format!("ghi {rel}"))?;
        Ok(())
    }

    /// Ghi nhận một thư mục app tạo (gỡ = xóa cả thư mục). Thư mục phải chưa có sẵn trong game.
    pub fn tao_thu_muc(&mut self, rel: &str) -> Result<()> {
        if self.ds.thu_muc_tao.iter().any(|x| x == rel) {
            return Ok(());
        }
        let p = noi(&self.goc, rel);
        if p.exists() {
            bail!("thư mục {rel} đã có sẵn trong game, không ghi đè");
        }
        self.ds.thu_muc_tao.push(rel.to_string());
        self.luu()?;
        fs::create_dir_all(&p)?;
        Ok(())
    }
}

/// Gỡ: trả file gốc, xóa file / thư mục app tạo, xóa thư mục sao lưu. Trả số file đã trả lại.
pub fn go(goc: &Path) -> Result<usize> {
    let Some(ds) = doc_ds(goc)? else {
        return Ok(0);
    };
    let bk = goc.join(THU_MUC);
    let mut n = 0;
    for rel in &ds.thay {
        let tu = noi(&bk, rel);
        if tu.is_file() {
            fs::copy(&tu, noi(goc, rel)).with_context(|| format!("trả lại {rel}"))?;
            n += 1;
        }
    }
    for rel in &ds.tao {
        let p = noi(goc, rel);
        let _ = fs::remove_file(&p);
        // Ren'Py tự biên dịch .rpy → .rpyc
        if rel.ends_with(".rpy") {
            let _ = fs::remove_file(p.with_extension("rpyc"));
        }
    }
    for rel in &ds.thu_muc_tao {
        let p = noi(goc, rel);
        if p.is_dir() {
            fs::remove_dir_all(&p).with_context(|| format!("xóa {rel}"))?;
            // thư mục cha do app tạo cùng lúc (vd game\tl) – chỉ xóa nếu rỗng
            if let Some(c) = p.parent() {
                let _ = fs::remove_dir(c);
            }
        }
    }
    fs::remove_dir_all(&bk).context("xóa thư mục _viet_hoa_goc")?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sao_luu_va_go() {
        let t = tempfile::tempdir().unwrap();
        let g = t.path();
        fs::create_dir_all(g.join("data")).unwrap();
        fs::write(g.join("data/A.json"), b"goc").unwrap();
        let mut s = SaoLuu::mo(g, "rpgmaker").unwrap();
        s.ghi("data/A.json", b"viet").unwrap();
        s.ghi("data/A.json", b"viet2").unwrap();
        s.ghi("fonts/moi.ttf", b"f").unwrap();
        s.tao_thu_muc("game/tl/viethoa").unwrap();
        fs::write(g.join("game/tl/viethoa/x.rpyc"), b"x").unwrap();
        assert_eq!(fs::read(g.join("data/A.json")).unwrap(), b"viet2");
        // đọc lại vẫn ra bản gốc
        let s = SaoLuu::mo(g, "rpgmaker").unwrap();
        assert_eq!(s.doc_goc("data/A.json").unwrap(), b"goc");
        assert!(da_cai(g));
        assert!(SaoLuu::mo(g, "renpy").is_err());
        assert_eq!(go(g).unwrap(), 1);
        assert_eq!(fs::read(g.join("data/A.json")).unwrap(), b"goc");
        assert!(!g.join("fonts/moi.ttf").exists());
        assert!(!g.join("game/tl/viethoa").exists());
        assert!(!g.join(THU_MUC).exists());
        assert!(!da_cai(g));
    }
}
