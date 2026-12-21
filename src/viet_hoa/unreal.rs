//! Việt hóa game Unreal Engine (UE4 / UE5) có gói `.pak` không mã hóa.
//!
//! - Nhận diện: thư mục `Paks` chứa các file `.pak` (vd Remnant: From the Ashes).
//! - Trích chữ: đọc thẳng `*.locres` tiếng Anh từ bên trong pak (chỉ seek tới file con, không giải nén cả gói).
//! - Cài: đóng gói mod `pakchunk99-viethoa_P.pak` (cùng phiên bản pak với game) đặt cạnh pak gốc trong
//!   `Paks`; chứa các `.locres` đã dịch (ghi đè đúng đường dẫn gốc) và, nếu chọn, font Be Vietnam Pro thay
//!   cho các `.ufont`. Không sửa file gốc. Gỡ = xóa đúng 1 file mod.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::do_file;
use super::unreal_pak::{GhiPak, MucPak, Pak, MOUNT_CHUAN};
use super::viec_dich::{BangTen, ViecDich};
use crate::duong_dan;

pub const ENGINE: &str = "unreal_pak";
pub const TEN_MOD: &str = "pakchunk99-viethoa_P.pak";

const FONT_THUONG: &[u8] = include_bytes!("../../assets/fonts/BeVietnamPro-Regular.ttf");
const FONT_DAM: &[u8] = include_bytes!("../../assets/fonts/BeVietnamPro-Bold.ttf");

const HUONG_DAN: &str = "Bạn là dịch giả chuyên Việt hóa game Unreal Engine.
- Dịch tiếng Anh sang tiếng Việt tự nhiên, đúng giọng nhân vật và bối cảnh game; xưng hô hợp ngữ cảnh.
- Giữ NGUYÊN mọi chỗ giữ chỗ như {0}, {1}, {Name}, %s, %d, %1 và mọi thẻ <...> (vd <RichText.Bold>...</>, <br>): không dịch, không thêm, không bớt.
- Giữ nguyên ký tự xuống dòng và ký hiệu; không gộp hay tách câu.
- Giữ nguyên tên nhân vật, địa danh, tên riêng. Tên vật phẩm, kỹ năng, menu: ngắn gọn như game Việt hóa chính thức.
- Chuỗi không có gì để dịch: trả lại y nguyên.";

/// Các pak của game (không tính mod của app), theo thứ tự tên.
pub fn nhan_dang(goc: &Path) -> Option<Vec<PathBuf>> {
    let mut ra = Vec::new();
    tim_paks(goc, 0, &mut ra);
    if ra.is_empty() {
        return None;
    }
    ra.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    Some(ra)
}

fn tim_paks(d: &Path, sau: usize, ra: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    let la_paks = d
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("paks"));
    for e in rd.flatten() {
        let p = e.path();
        let ten = e.file_name().to_string_lossy().to_lowercase();
        if p.is_dir() {
            if sau < 5
                && !matches!(
                    ten.as_str(),
                    "_viet_hoa_goc" | "saved" | "binaries" | "intermediate" | "logs"
                )
            {
                tim_paks(&p, sau + 1, ra);
            }
        } else if la_paks && ten.ends_with(".pak") && ten != TEN_MOD {
            ra.push(p);
        }
    }
}

fn thu_muc_du_lieu(goc: &Path) -> PathBuf {
    duong_dan::viet_hoa_game().join(format!("unreal_{}", super::rpg_maker::ten_thu_muc(goc)))
}

pub fn doc_khoa_aes_luu(goc: &Path) -> String {
    std::fs::read_to_string(thu_muc_du_lieu(goc).join("khoa_aes.txt"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn luu_khoa_aes(goc: &Path, khoa: &str) {
    let f = thu_muc_du_lieu(goc).join("khoa_aes.txt");
    let k = khoa.trim();
    if k.is_empty() {
        let _ = std::fs::remove_file(f);
    } else {
        let _ = duong_dan::ghi_file(&f, k.as_bytes());
    }
}

fn la_ten_ngon_ngu(s: &str) -> bool {
    let b = s.as_bytes();
    let dau = s.split(['-', '_']).next().unwrap_or("");
    (2..=3).contains(&dau.len())
        && dau.bytes().all(|c| c.is_ascii_alphabetic())
        && !b.is_empty()
        && s.len() <= 12
}

fn khoa_duong_dan(pak: &Pak, m: &MucPak) -> String {
    pak.day_du(m)
        .replace('\\', "/")
        .trim_start_matches("../")
        .trim_start_matches('/')
        .to_string()
}

struct FileLocres {
    /// đường dẫn so với `../../../`
    duong: String,
    noi_dung: Vec<u8>,
}

struct Ufont {
    pak: PathBuf,
    muc: MucPak,
    duong: String,
}

pub struct UnrealPak {
    pub goc: PathBuf,
    /// thư mục `Paks` nơi đặt mod
    pub thu_muc_paks: PathBuf,
    pub phien_ban_pak: u32,
    so_ten_nen: usize,
    khoa_aes: Option<[u8; 32]>,
    locres: Vec<FileLocres>,
    ufont: Vec<Ufont>,
    /// pak không đọc được (mã hóa...) – để báo người dùng
    pub pak_loi: Vec<String>,
    pub so_pak: usize,
    pub cau: Vec<String>,
    pub viec: ViecDich,
    pub ket_qua_cai: String,
}

impl UnrealPak {
    pub fn nap(goc: &Path, ten_game: &str, bao: &dyn Fn(&str)) -> Result<Self> {
        let Some(paks) = nhan_dang(goc) else {
            bail!("không thấy file .pak nào trong thư mục Paks của game");
        };
        let khoa_chu = doc_khoa_aes_luu(goc);
        let khoa_aes = super::unreal_pak::doc_khoa_aes(&khoa_chu)?;
        let mut loi: Vec<String> = Vec::new();
        // khóa đường dẫn → (chỉ số pak, mục); pak sau (tên lớn hơn) ghi đè pak trước
        let mut locres_tim: BTreeMap<String, (usize, MucPak)> = BTreeMap::new();
        let mut ufont_tim: BTreeMap<String, (usize, MucPak)> = BTreeMap::new();
        let mut doc: Vec<Option<Pak>> = Vec::new();
        for (i, p) in paks.iter().enumerate() {
            bao(&format!(
                "Đọc chỉ mục {} ({}/{})",
                p.file_name().unwrap_or_default().to_string_lossy(),
                i + 1,
                paks.len()
            ));
            match Pak::mo_voi_khoa(p, khoa_aes) {
                Ok(pak) => {
                    for m in &pak.tep {
                        let thap = m.duong.to_lowercase();
                        if thap.ends_with(".locres") {
                            locres_tim.insert(khoa_duong_dan(&pak, m), (i, m.clone()));
                        } else if thap.ends_with(".ufont") {
                            ufont_tim.insert(khoa_duong_dan(&pak, m), (i, m.clone()));
                        }
                    }
                    doc.push(Some(pak));
                }
                Err(e) => {
                    loi.push(format!(
                        "{}: {e:#}",
                        p.file_name().unwrap_or_default().to_string_lossy()
                    ));
                    doc.push(None);
                }
            }
        }
        // chọn .locres tiếng Anh
        let cha = |k: &str| -> String {
            let mut it = k.rsplit('/');
            it.next();
            it.next().unwrap_or("").to_string()
        };
        let mut chon: Vec<&String> = locres_tim
            .keys()
            .filter(|k| {
                let c = cha(k).to_lowercase();
                c == "en" || c.starts_with("en-") || c.starts_with("en_")
            })
            .collect();
        if chon.is_empty() {
            chon = locres_tim
                .keys()
                .filter(|k| !la_ten_ngon_ngu(&cha(k)))
                .collect();
        }
        if chon.is_empty() {
            let mut m = if locres_tim.is_empty() {
                "không thấy file .locres nào trong các pak. Game có thể để chữ trong IoStore (.utoc/.ucas), trong file .uasset/.uexp, hoặc dùng pak mã hóa".to_string()
            } else {
                format!(
                    "chỉ thấy .locres của ngôn ngữ khác ({}), không có bản tiếng Anh để dịch",
                    locres_tim
                        .keys()
                        .map(|k| cha(k))
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            if !loi.is_empty() {
                m.push_str(&format!(" (pak không đọc được: {})", loi.join("; ")));
            }
            bail!(m);
        }
        let mut locres = Vec::new();
        let mut phien_ban = 0;
        let mut so_ten_nen = 0;
        let mut thu_muc_paks = PathBuf::new();
        for k in chon {
            let (i, m) = &locres_tim[k];
            let pak = doc[*i].as_ref().unwrap();
            bao(&format!("Đọc {k} từ {}", pak.duong.display()));
            let nd = pak.doc(m).with_context(|| format!("đọc {k} trong pak"))?;
            if phien_ban == 0 {
                phien_ban = pak.phien_ban;
                so_ten_nen = pak.so_ten_nen;
                thu_muc_paks = pak.duong.parent().unwrap_or(goc).to_path_buf();
            }
            locres.push(FileLocres {
                duong: k.clone(),
                noi_dung: nd,
            });
        }
        let ufont: Vec<Ufont> = ufont_tim
            .into_iter()
            .filter_map(|(k, (i, m))| {
                doc[i].as_ref().map(|p| Ufont {
                    pak: p.duong.clone(),
                    muc: m,
                    duong: k,
                })
            })
            .collect();

        let dang = do_file::dang("locres").context("thiếu bộ đọc .locres")?;
        let mut thay = std::collections::HashSet::new();
        let mut cau = Vec::new();
        for f in &locres {
            let ds = dang
                .doc(&f.noi_dung)
                .with_context(|| format!("phân tích {}", f.duong))?;
            for (_, t) in ds {
                if thay.insert(t.clone()) {
                    cau.push(t);
                }
            }
        }
        let thu_muc = thu_muc_du_lieu(goc);
        std::fs::create_dir_all(&thu_muc)?;
        let mut viec = ViecDich::moi(
            thu_muc,
            &format!("{HUONG_DAN}\n- Game: {ten_game}."),
            BangTen::tao(std::iter::empty()),
        );
        viec.ten_game = crate::kho_kien_thuc::ten_game(super::tim_game::LoaiGame::Khac, ten_game);
        Ok(Self {
            goc: goc.to_path_buf(),
            thu_muc_paks,
            phien_ban_pak: phien_ban,
            so_ten_nen,
            khoa_aes,
            locres,
            ufont,
            pak_loi: loi,
            so_pak: paks.len(),
            cau,
            viec,
            ket_qua_cai: String::new(),
        })
    }

    pub fn cau_can_dich(&self) -> Vec<String> {
        self.viec.cau_can_dich(self.cau.iter().map(String::as_str))
    }

    /// (tổng câu, đã dịch, còn, ký tự còn)
    pub fn thong_ke(&self) -> (usize, usize, usize, usize) {
        let con = self.cau_can_dich();
        let ky = con.iter().map(|c| c.chars().count()).sum();
        (self.cau.len(), self.cau.len() - con.len(), con.len(), ky)
    }

    pub fn duong_mod(&self) -> PathBuf {
        self.thu_muc_paks.join(TEN_MOD)
    }

    pub fn da_cai(&self) -> bool {
        self.duong_mod().is_file()
    }

    pub fn so_locres(&self) -> usize {
        self.locres.len()
    }

    /// Trả về toàn bộ `(namespace, key, câu_tiếng_Anh)` từ các `.locres` đã nạp.
    pub fn khoa_va_chu(&self) -> Vec<(String, String, String)> {
        let mut ra = Vec::new();
        for f in &self.locres {
            if let Ok(ds) = do_file::doc_locres_co_khoa(&f.noi_dung) {
                ra.extend(ds);
            }
        }
        ra
    }

    pub fn so_ufont(&self) -> usize {
        self.ufont.len()
    }

    /// Đóng gói mod. `font`: thay các .ufont bằng Be Vietnam Pro (chỉ font TrueType đủ chỗ).
    pub fn cai(&mut self, font: bool, bao: &dyn Fn(&str)) -> Result<()> {
        let dang = do_file::dang("locres").context("thiếu bộ đọc .locres")?;
        let mut g = GhiPak::moi(self.phien_ban_pak, self.so_ten_nen)?;
        let mut so_cau = 0usize;
        for f in &self.locres {
            bao(&format!("Ghi {}", f.duong));
            let mut n = 0;
            let ra = dang.ghi(&f.noi_dung, &mut |t| {
                let v = self.viec.tim(t)?;
                n += 1;
                Some(v)
            })?;
            so_cau += n;
            g.tep.insert(f.duong.clone(), ra);
        }
        let mut so_font = 0usize;
        let mut bo_qua_font = 0usize;
        if font {
            for (i, u) in self.ufont.iter().enumerate() {
                bao(&format!("Font {}/{}", i + 1, self.ufont.len()));
                let ten = u.duong.to_lowercase();
                if ["icon", "symbol", "glyph", "emoji", "cjk", "arab", "thai"]
                    .iter()
                    .any(|k| ten.contains(k))
                {
                    continue;
                }
                let pak = Pak::mo_voi_khoa(&u.pak, self.khoa_aes)?;
                let Ok(cu) = pak.doc(&u.muc) else {
                    bo_qua_font += 1;
                    continue;
                };
                let la_ttf = cu.starts_with(&[0, 1, 0, 0]) || cu.starts_with(b"true");
                let moi = if ["bold", "black", "heavy"].iter().any(|k| ten.contains(k)) {
                    FONT_DAM
                } else {
                    FONT_THUONG
                };
                if !la_ttf || moi.len() > cu.len() {
                    bo_qua_font += 1;
                    continue;
                }
                // giữ đúng kích thước file gốc (tài nguyên .uasset ghi sẵn số byte) bằng cách đệm 0
                let mut b = moi.to_vec();
                b.resize(cu.len(), 0);
                g.tep.insert(u.duong.clone(), b);
                so_font += 1;
            }
        }
        if so_cau == 0 && so_font == 0 {
            bail!("chưa có câu nào được dịch để ghi (hãy dịch trước)");
        }
        bao("Đóng gói pak");
        std::fs::create_dir_all(&self.thu_muc_paks)?;
        g.ghi(&self.duong_mod())
            .with_context(|| format!("ghi {}", self.duong_mod().display()))?;
        self.ket_qua_cai = format!(
            "Đã tạo {TEN_MOD} ({so_cau} chỗ chữ trong {} file .locres{}) trong {}.",
            self.locres.len(),
            if font {
                format!(", font Việt thay {so_font} .ufont, bỏ qua {bo_qua_font} font không hợp")
            } else {
                String::new()
            },
            self.thu_muc_paks.display()
        );
        Ok(())
    }

    /// Gỡ: xóa đúng file mod.
    pub fn go(&self) -> Result<usize> {
        let p = self.duong_mod();
        if p.is_file() {
            std::fs::remove_file(&p).with_context(|| format!("xóa {}", p.display()))?;
            return Ok(1);
        }
        Ok(0)
    }
}

#[allow(dead_code)]
const _: &str = MOUNT_CHUAN;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_ngon_ngu() {
        assert!(la_ten_ngon_ngu("en"));
        assert!(la_ten_ngon_ngu("zh-Hans"));
        assert!(!la_ten_ngon_ngu("Game"));
        assert!(!la_ten_ngon_ngu("Localization"));
    }

    #[test]
    fn tim_pak_trong_thu_muc() {
        let d = tempfile::tempdir().unwrap();
        let paks = d.path().join("Remnant/Content/Paks");
        std::fs::create_dir_all(&paks).unwrap();
        std::fs::write(paks.join("pakchunk0-WindowsNoEditor.pak"), b"x").unwrap();
        std::fs::write(paks.join(TEN_MOD), b"x").unwrap();
        let r = nhan_dang(d.path()).unwrap();
        assert_eq!(r.len(), 1);
        assert!(nhan_dang(&paks.join("..")).is_some());
    }
}
