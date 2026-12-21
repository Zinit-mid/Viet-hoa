//! Việt hóa game Godot Engine (`.pck`, bản 1 & 2 – Godot 3 / 4).
//!
//! - Nhận diện: thư mục game có file `.pck` chuẩn `GDPC`.
//! - Trích chữ: đọc trực tiếp các file `.po`, `.csv`, `.json`, `.yaml`, `.txt` tiếng Anh nằm trong `.pck`.
//! - Cài: sao lưu file `.pck` gốc sang `_viet_hoa_goc` (lần đầu) rồi ghi `.pck` đã vá chữ tiếng Việt.
//! - Gỡ: trả lại file `.pck` gốc.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use viet_hoa_core::godot_pck::{MucPck, Pck};

use super::do_file;
use super::sao_luu_goc::{self, SaoLuu};
use super::viec_dich::{BangTen, ViecDich};
use crate::duong_dan;

pub const ENGINE: &str = "godot";

const HUONG_DAN: &str = "Bạn là dịch giả chuyên Việt hóa game Godot Engine.
- Dịch tiếng Anh sang tiếng Việt tự nhiên, đúng giọng nhân vật; xưng hô hợp ngữ cảnh.
- Giữ NGUYÊN mọi thẻ định dạng như [b], [/b], [color=...], {0}, {name}, %s, %d, \\n.
- Giữ nguyên tên nhân vật, địa danh, tên riêng. Tên vật phẩm, menu: ngắn gọn như game Việt hóa chính thức.
- Chuỗi không có gì để dịch: trả lại y nguyên.";

/// Tìm file `.pck` lớn nhất (file chính của game) trong thư mục game.
pub fn nhan_dang(goc: &Path) -> Option<PathBuf> {
    let mut tot: Option<(u64, PathBuf)> = None;
    let Ok(rd) = std::fs::read_dir(goc) else {
        return None;
    };
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let ten = e.file_name().to_string_lossy().to_lowercase();
        if !ten.ends_with(".pck") {
            continue;
        }
        let co = e.metadata().map(|m| m.len()).unwrap_or(0);
        if co < 96 {
            continue;
        }
        // kiểm tra 4 byte đầu GDPC
        if let Ok(mut f) = std::fs::File::open(&p) {
            use std::io::Read;
            let mut mg = [0u8; 4];
            if f.read_exact(&mut mg).is_ok() && u32::from_le_bytes(mg) == viet_hoa_core::godot_pck::MAGIC {
                if tot.as_ref().is_none_or(|(c, _)| co > *c) {
                    tot = Some((co, p));
                }
            }
        }
    }
    tot.map(|(_, p)| p)
}

struct TepChu {
    duong: String,
    loai: &'static str,
    noi_dung: Vec<u8>,
}

pub struct GodotPck {
    pub goc: PathBuf,
    pub ten_pck: String,
    pub phien_ban_pck: u32,
    pub godot: [u32; 3],
    tep: Vec<TepChu>,
    pub cau: Vec<String>,
    pub viec: ViecDich,
    pub ket_qua_cai: String,
}

fn duoi_ho_tro(duong: &str) -> Option<&'static str> {
    let thap = duong.to_lowercase();
    if thap.ends_with(".po") {
        Some("po")
    } else if thap.ends_with(".csv") {
        Some("csv")
    } else if thap.ends_with(".json") {
        Some("json")
    } else if thap.ends_with(".yaml") || thap.ends_with(".yml") {
        Some("yaml")
    } else {
        None
    }
}

fn nen_bo_qua(duong: &str) -> bool {
    let thap = duong.to_lowercase();
    thap.contains("/addons/")
        || thap.contains("/.godot/")
        || thap.contains("/.import/")
        || thap.contains("license")
        || thap.contains("readme")
}

impl GodotPck {
    pub fn nap(goc: &Path, ten_game: &str, bao: &dyn Fn(&str)) -> Result<Self> {
        let Some(pck_path) = nhan_dang(goc) else {
            bail!("không thấy file .pck của Godot trong thư mục game");
        };
        let ten_pck = pck_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let sl = SaoLuu::mo(goc, ENGINE)?;
        let pck_goc = sl.ban_goc(&ten_pck).unwrap_or_else(|| pck_path.clone());
        bao(&format!("Đọc mục lục {ten_pck}..."));
        let pck = Pck::mo(&pck_goc)?;

        let ung_vien: Vec<(&MucPck, &'static str)> = pck
            .tep
            .iter()
            .filter_map(|m| {
                if nen_bo_qua(&m.duong) || m.kich_thuoc == 0 || m.kich_thuoc > (20 << 20) {
                    return None;
                }
                Some((m, duoi_ho_tro(&m.duong)?))
            })
            .collect();

        let mut tep = Vec::new();
        let mut thay = HashSet::new();
        let mut cau = Vec::new();
        for (i, (m, loai)) in ung_vien.iter().enumerate() {
            if i % 10 == 0 {
                bao(&format!("Đọc chữ trong .pck ({}/{})", i + 1, ung_vien.len()));
            }
            let Ok(nd) = pck.doc(m) else { continue };
            let Some(dang) = do_file::dang(loai) else {
                continue;
            };
            let Ok(ds) = dang.doc(&nd) else { continue };
            if ds.is_empty() {
                continue;
            }
            let mut them = 0usize;
            for (_, t) in ds {
                if thay.insert(t.clone()) {
                    cau.push(t);
                }
                them += 1;
            }
            if them > 0 {
                tep.push(TepChu {
                    duong: m.duong.clone(),
                    loai,
                    noi_dung: nd,
                });
            }
        }
        if cau.is_empty() {
            bail!(
                "không thấy file chữ (.po / .csv / .json / .yaml) đọc được trong {ten_pck} ({} file bên trong). Game có thể biên dịch lời thoại sang .translation nhị phân",
                pck.tep.len()
            );
        }
        let thu_muc = duong_dan::viet_hoa_game()
            .join(format!("godot_{}", super::rpg_maker::ten_thu_muc(goc)));
        std::fs::create_dir_all(&thu_muc)?;
        let mut viec = ViecDich::moi(
            thu_muc,
            &format!("{HUONG_DAN}\n- Game: {ten_game}."),
            BangTen::tao(std::iter::empty()),
        );
        viec.ten_game = crate::kho_kien_thuc::ten_game(super::tim_game::LoaiGame::Khac, ten_game);
        Ok(Self {
            goc: goc.to_path_buf(),
            ten_pck,
            phien_ban_pck: pck.phien_ban,
            godot: pck.godot,
            tep,
            cau,
            viec,
            ket_qua_cai: String::new(),
        })
    }

    pub fn cau_can_dich(&self) -> Vec<String> {
        self.viec.cau_can_dich(self.cau.iter().map(String::as_str))
    }

    pub fn thong_ke(&self) -> (usize, usize, usize, usize) {
        let con = self.cau_can_dich();
        let ky = con.iter().map(|c| c.chars().count()).sum();
        (self.cau.len(), self.cau.len() - con.len(), con.len(), ky)
    }

    pub fn da_cai(&self) -> bool {
        sao_luu_goc::da_cai(&self.goc)
    }

    pub fn so_tep(&self) -> usize {
        self.tep.len()
    }

    pub fn cai(&mut self, bao: &dyn Fn(&str)) -> Result<()> {
        let mut sl = SaoLuu::mo(&self.goc, ENGINE)?;
        let mut thay: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut so_cau = 0usize;
        for (i, t) in self.tep.iter().enumerate() {
            bao(&format!("Ghi chữ ({}/{})", i + 1, self.tep.len()));
            let dang = do_file::dang(t.loai).context("thiếu bộ đọc định dạng")?;
            let mut n = 0usize;
            let moi = dang.ghi(&t.noi_dung, &mut |en| {
                let vi = self.viec.tim(en)?;
                n += 1;
                Some(vi)
            })?;
            if n > 0 {
                so_cau += n;
                thay.insert(t.duong.clone(), moi);
            }
        }
        if so_cau == 0 {
            bail!("chưa có câu nào được dịch để ghi (hãy dịch trước)");
        }
        // đảm bảo bản gốc .pck đã sao lưu trước khi ghi đè
        let dich = self.goc.join(&self.ten_pck);
        if sl.ban_goc(&self.ten_pck).is_none() || !self.goc.join(sao_luu_goc::THU_MUC).join(&self.ten_pck).is_file() {
            bao(&format!("Sao lưu {} gốc...", self.ten_pck));
            let goc_bytes = std::fs::read(&dich).with_context(|| format!("đọc {}", dich.display()))?;
            sl.ghi(&self.ten_pck, &goc_bytes)?;
        }
        let pck_goc = sl.ban_goc(&self.ten_pck).unwrap_or_else(|| dich.clone());
        bao(&format!("Đóng gói lại {}...", self.ten_pck));
        let pck = Pck::mo(&pck_goc)?;
        pck.ghi_thay(&dich, &thay)?;
        self.ket_qua_cai = format!(
            "Đã ghi {so_cau} chỗ chữ vào {} file trong {}. Bản gốc ở thư mục {} trong game.",
            thay.len(),
            self.ten_pck,
            sao_luu_goc::THU_MUC
        );
        Ok(())
    }

    pub fn go(&self) -> Result<usize> {
        sao_luu_goc::go(&self.goc)
    }
}
