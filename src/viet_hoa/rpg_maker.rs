//! Việt hóa game RPG Maker MV / MZ: chữ nằm trong `data/*.json` (MV: `www/data`).
//!
//! - Trích: tên / mô tả trong cơ sở dữ liệu, chữ hệ thống (System.json), lời thoại (lệnh 401 gộp
//!   cả khung thành một câu, 405 chữ cuộn), lựa chọn (102 / 402), đổi biệt danh / tiểu sử (324 / 325).
//!   Tên nhân vật (Actors.name, tên người nói) giữ nguyên.
//! - Mã điều khiển (`\C[2]`, `\N[1]`, `\.`, `\{`...) đổi thành thẻ `{\C[2]}` để máy dịch giữ nguyên.
//! - Ghi: luôn đọc từ bản gốc (đã sao lưu), thay chữ đã dịch, ngắt dòng lại lời thoại (thêm lệnh 401 nếu
//!   dài hơn; khung thoại tự sang trang). Font Việt: MV sửa `fonts/gamefont.css`, MZ sửa
//!   `System.json > advanced.mainFontFilename`.
//! - Gỡ: trả lại file gốc (xem sao_luu_goc).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{bail, Context, Result};
use regex::Regex;
use serde_json::Value;

use super::sao_luu_goc::{self, SaoLuu, FONT_VIET, GIAY_PHEP_FONT, TEN_FONT_VIET};
use super::viec_dich::{khong_can_dich, BangTen, ViecDich};
use crate::duong_dan;

pub const ENGINE: &str = "rpgmaker";

/// Số ký tự mỗi dòng lời thoại khi ngắt lại (ước theo khung 816 px, font ~28 px).
const DONG_CO_MAT: usize = 44;
const DONG_KHONG_MAT: usize = 56;
const DONG_MO_TA: usize = 54;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BanRm {
    Mv,
    Mz,
}

impl BanRm {
    pub fn ten(self) -> &'static str {
        match self {
            BanRm::Mv => "RPG Maker MV",
            BanRm::Mz => "RPG Maker MZ",
        }
    }
}

/// Nhận ra game RPG Maker MV / MZ. Trả (bản, thư mục con chứa data: "" hoặc "www/").
pub fn nhan_dang(goc: &Path) -> Option<(BanRm, &'static str)> {
    for tien_to in ["www/", ""] {
        let b = sao_luu_goc::noi(goc, tien_to);
        if !b.join("data").join("System.json").is_file() {
            continue;
        }
        let js = b.join("js");
        if js.join("rmmz_core.js").is_file() {
            return Some((BanRm::Mz, tien_to));
        }
        if js.join("rpg_core.js").is_file() {
            return Some((BanRm::Mv, tien_to));
        }
    }
    None
}

// ---------------- mã điều khiển ----------------

fn re_ma() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"\\[A-Za-z]+\[[^\]\n]*\]|\\[A-Za-z]+<[^>\n]*>|\\[A-Za-z]+|\\[{}.|!><^$\\]")
            .unwrap()
    })
}

/// `\C[2]` → `{\C[2]}`; `\{` `\}` `\<` `\>` đổi tên để không lẫn với thẻ.
pub fn ma_hoa(s: &str) -> String {
    re_ma()
        .replace_all(s, |c: &regex::Captures| {
            let m = &c[0];
            let m = match m {
                "\\{" => "\\LB",
                "\\}" => "\\RB",
                "\\<" => "\\LT",
                "\\>" => "\\GT",
                x => x,
            };
            format!("{{{m}}}")
        })
        .into_owned()
}

pub fn giai_ma(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"\{(\\[^{}]*)\}").unwrap());
    r.replace_all(s, |c: &regex::Captures| match &c[1] {
        "\\LB" => "\\{".to_string(),
        "\\RB" => "\\}".to_string(),
        "\\LT" => "\\<".to_string(),
        "\\GT" => "\\>".to_string(),
        x => x.to_string(),
    })
    .into_owned()
}

/// Độ rộng ước tính (ký tự) của chữ đã giải mã: mã điều khiển không tính, trừ tên / biến.
fn do_rong(s: &str) -> usize {
    let mut n = 0;
    let mut cuoi = 0;
    for m in re_ma().find_iter(s) {
        n += s[cuoi..m.start()].chars().count();
        let t = m.as_str();
        n += match t.get(1..2).map(|c| c.to_ascii_uppercase()) {
            Some(c) if (c == "N" || c == "P") && t.contains('[') => 8,
            Some(c) if c == "V" && t.contains('[') => 4,
            Some(c) if c == "I" && t.contains('[') => 2,
            _ => 0,
        };
        cuoi = m.end();
    }
    n + s[cuoi..].chars().count()
}

/// Ngắt dòng theo từ, mỗi dòng ≤ `rong` ký tự (ước tính).
pub fn ngat_dong(s: &str, rong: usize) -> Vec<String> {
    let mut dong: Vec<String> = Vec::new();
    let mut hien = String::new();
    for tu in s.split_whitespace() {
        if !hien.is_empty() && do_rong(&hien) + 1 + do_rong(tu) > rong {
            dong.push(std::mem::take(&mut hien));
        }
        if !hien.is_empty() {
            hien.push(' ');
        }
        hien.push_str(tu);
    }
    if !hien.is_empty() || dong.is_empty() {
        dong.push(hien);
    }
    dong
}

// ---------------- đi qua chữ trong file ----------------

/// Hàm tra bản dịch: nhận câu đã mã hóa, trả bản Việt (đã mã hóa) nếu có.
type Tra<'a> = dyn FnMut(&str) -> Option<String> + 'a;

/// Một chuỗi đơn (tên, mô tả...). `rong`: ngắt dòng lại (mô tả 2 dòng).
fn chuoi(v: &mut Value, tra: &mut Tra, rong: Option<usize>) {
    let Some(s) = v.as_str() else { return };
    if s.trim().is_empty() {
        return;
    }
    let khoa = ma_hoa(s);
    if khong_can_dich(&khoa) {
        return;
    }
    if let Some(vi) = tra(&khoa) {
        let vi = giai_ma(&vi);
        *v = Value::String(match rong {
            Some(r) => ngat_dong(&vi, r).join("\n"),
            None => vi,
        });
    }
}

fn mang_chuoi(v: &mut Value, tra: &mut Tra) {
    if let Some(a) = v.as_array_mut() {
        for x in a {
            chuoi(x, tra, None);
        }
    }
}

fn truong(o: &mut Value, ten: &[&str], tra: &mut Tra, rong: Option<usize>) {
    for t in ten {
        if let Some(v) = o.get_mut(*t) {
            chuoi(v, tra, rong);
        }
    }
}

/// Danh sách lệnh sự kiện (`list`): gộp các dòng 401 / 405 liền nhau thành một câu.
fn danh_sach_lenh(list: &mut Value, tra: &mut Tra) {
    let Some(ds) = list.as_array_mut() else {
        return;
    };
    let cu = std::mem::take(ds);
    let mut moi: Vec<Value> = Vec::with_capacity(cu.len());
    let mut co_mat = false;
    let mut i = 0;
    while i < cu.len() {
        let mut lenh = cu[i].clone();
        let ma = lenh["code"].as_i64().unwrap_or(0);
        match ma {
            101 => {
                co_mat = lenh["parameters"][0]
                    .as_str()
                    .is_some_and(|f| !f.is_empty());
                moi.push(lenh);
                i += 1;
            }
            401 | 405 => {
                let mut j = i;
                let mut dong: Vec<String> = Vec::new();
                while j < cu.len() && cu[j]["code"].as_i64() == Some(ma) {
                    dong.push(cu[j]["parameters"][0].as_str().unwrap_or("").to_string());
                    j += 1;
                }
                let cau = dong
                    .iter()
                    .map(|d| d.trim())
                    .filter(|d| !d.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let khoa = ma_hoa(&cau);
                let vi = if khong_can_dich(&khoa) {
                    None
                } else {
                    tra(&khoa)
                };
                match vi {
                    Some(vi) => {
                        let rong = if ma == 401 && co_mat {
                            DONG_CO_MAT
                        } else {
                            DONG_KHONG_MAT
                        };
                        for d in ngat_dong(&giai_ma(&vi), rong) {
                            let mut l = cu[i].clone();
                            l["parameters"] = Value::Array(vec![Value::String(d)]);
                            moi.push(l);
                        }
                    }
                    None => moi.extend(cu[i..j].iter().cloned()),
                }
                i = j;
            }
            102 => {
                mang_chuoi(&mut lenh["parameters"][0], tra);
                moi.push(lenh);
                i += 1;
            }
            402 | 324 | 325 => {
                chuoi(&mut lenh["parameters"][1], tra, None);
                moi.push(lenh);
                i += 1;
            }
            _ => {
                moi.push(lenh);
                i += 1;
            }
        }
    }
    *ds = moi;
}

fn trang_su_kien(pages: &mut Value, tra: &mut Tra) {
    if let Some(ps) = pages.as_array_mut() {
        for p in ps {
            danh_sach_lenh(&mut p["list"], tra);
        }
    }
}

/// Đi qua chữ của một file data theo tên file.
fn di_file(ten: &str, v: &mut Value, tra: &mut Tra) {
    let moi_muc = |v: &mut Value, f: &mut dyn FnMut(&mut Value)| {
        if let Some(a) = v.as_array_mut() {
            for x in a.iter_mut().filter(|x| x.is_object()) {
                f(x);
            }
        }
    };
    match ten {
        "Actors.json" => moi_muc(v, &mut |x| {
            truong(x, &["nickname"], tra, None);
            truong(x, &["profile"], tra, Some(DONG_MO_TA));
        }),
        "Classes.json" | "Enemies.json" => moi_muc(v, &mut |x| truong(x, &["name"], tra, None)),
        "Items.json" | "Weapons.json" | "Armors.json" => moi_muc(v, &mut |x| {
            truong(x, &["name"], tra, None);
            truong(x, &["description"], tra, Some(DONG_MO_TA));
        }),
        "Skills.json" => moi_muc(v, &mut |x| {
            truong(x, &["name", "message1", "message2"], tra, None);
            truong(x, &["description"], tra, Some(DONG_MO_TA));
        }),
        "States.json" => moi_muc(v, &mut |x| {
            truong(
                x,
                &["name", "message1", "message2", "message3", "message4"],
                tra,
                None,
            )
        }),
        "Troops.json" => moi_muc(v, &mut |x| trang_su_kien(&mut x["pages"], tra)),
        "CommonEvents.json" => moi_muc(v, &mut |x| danh_sach_lenh(&mut x["list"], tra)),
        "System.json" => {
            truong(v, &["gameTitle", "currencyUnit"], tra, None);
            for k in [
                "elements",
                "skillTypes",
                "weaponTypes",
                "armorTypes",
                "equipTypes",
            ] {
                mang_chuoi(&mut v[k], tra);
            }
            let t = &mut v["terms"];
            for k in ["basic", "commands", "params"] {
                mang_chuoi(&mut t[k], tra);
            }
            if let Some(m) = t["messages"].as_object_mut() {
                for x in m.values_mut() {
                    chuoi(x, tra, None);
                }
            }
        }
        _ if la_map(ten) => {
            truong(v, &["displayName"], tra, None);
            moi_muc(&mut v["events"], &mut |x| {
                trang_su_kien(&mut x["pages"], tra)
            });
        }
        _ => {}
    }
}

fn la_map(ten: &str) -> bool {
    ten.len() == 11
        && ten.starts_with("Map")
        && ten.ends_with(".json")
        && ten[3..6].bytes().all(|b| b.is_ascii_digit())
}

const FILE_CO_DINH: [&str; 11] = [
    "Actors.json",
    "Classes.json",
    "Skills.json",
    "Items.json",
    "Weapons.json",
    "Armors.json",
    "Enemies.json",
    "Troops.json",
    "States.json",
    "CommonEvents.json",
    "System.json",
];

/// Đọc JSON (bỏ BOM nếu có).
fn doc_json(b: &[u8]) -> Result<Value> {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    Ok(serde_json::from_slice(b)?)
}

const HUONG_DAN: &str = "Bạn là dịch giả chuyên Việt hóa game nhập vai (RPG Maker).
- Dịch tiếng Anh sang tiếng Việt tự nhiên, đúng giọng nhân vật; xưng hô hợp ngữ cảnh.
- Giữ NGUYÊN mọi thẻ dạng {\\...} (vd {\\C[2]}, {\\N[1]}, {\\.}, {\\LB}) và thẻ <...>: không dịch, không thêm, không bớt, đặt đúng chỗ tương ứng.
- Giữ nguyên tên nhân vật, địa danh, tên riêng.
- Tên vật phẩm, kỹ năng, menu: ngắn gọn như game Việt hóa chính thức.
- Giữ nguyên số và ký hiệu. Chuỗi không có gì để dịch: trả lại y nguyên.";

pub struct RpgMaker {
    pub goc: PathBuf,
    pub ban: BanRm,
    /// "" hoặc "www/"
    tien_to: &'static str,
    /// các file data có chữ (tên file)
    tep: Vec<String>,
    /// các câu (đã mã hóa, không trùng)
    pub cau: Vec<String>,
    pub viec: ViecDich,
    pub ket_qua_cai: String,
}

impl RpgMaker {
    pub fn nap(goc: &Path, ten_game: &str) -> Result<Self> {
        let Some((ban, tien_to)) = nhan_dang(goc) else {
            bail!("không thấy data/System.json + js/rpg_core.js (MV) hoặc js/rmmz_core.js (MZ)");
        };
        let sl = SaoLuu::mo(goc, ENGINE)?;
        let thu_data = sao_luu_goc::noi(goc, &format!("{tien_to}data"));
        // đọc danh sách Map từ thư mục game (Map do app ghi vẫn trùng tên)
        let mut tep: Vec<String> = FILE_CO_DINH.iter().map(|s| s.to_string()).collect();
        let mut maps: Vec<String> = std::fs::read_dir(&thu_data)
            .with_context(|| format!("đọc {}", thu_data.display()))?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| la_map(n))
            .collect();
        maps.sort();
        tep.extend(maps);

        let mut cau: Vec<String> = Vec::new();
        let mut thay = std::collections::HashSet::new();
        let mut ten_rieng: Vec<String> = Vec::new();
        let mut co: Vec<String> = Vec::new();
        for t in &tep {
            let rel = format!("{tien_to}data/{t}");
            let b = match sl.doc_goc(&rel) {
                Ok(b) => b,
                Err(_) if !sao_luu_goc::noi(goc, &rel).exists() => continue,
                Err(e) => return Err(e),
            };
            let mut v = doc_json(&b).with_context(|| format!("JSON lỗi: {rel}"))?;
            if t == "Actors.json" {
                if let Some(a) = v.as_array() {
                    ten_rieng.extend(
                        a.iter()
                            .filter_map(|x| x["name"].as_str())
                            .map(String::from),
                    );
                }
            }
            di_file(t, &mut v, &mut |k| {
                if thay.insert(k.to_string()) {
                    cau.push(k.to_string());
                }
                None
            });
            co.push(t.clone());
        }
        let thu_muc = duong_dan::viet_hoa_game().join(format!("rpgmaker_{}", ten_thu_muc(goc)));
        std::fs::create_dir_all(&thu_muc)?;
        let mut viec = ViecDich::moi(
            thu_muc,
            &format!("{HUONG_DAN}\n- Game: {ten_game} ({}).", ban.ten()),
            BangTen::tao(ten_rieng.iter().map(String::as_str)),
        );
        viec.ten_game = crate::kho_kien_thuc::ten_game(super::tim_game::LoaiGame::Khac, ten_game);
        Ok(Self {
            goc: goc.to_path_buf(),
            ban,
            tien_to,
            tep: co,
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

    pub fn da_cai(&self) -> bool {
        sao_luu_goc::da_cai(&self.goc)
    }

    /// Ghi bản Việt hóa vào game (sao lưu bản gốc lần đầu). `font`: thay font Việt.
    pub fn cai(&mut self, font: bool, bao: &dyn Fn(&str)) -> Result<()> {
        let mut sl = SaoLuu::mo(&self.goc, ENGINE)?;
        let mut so_cau = 0usize;
        let mut so_tep = 0usize;
        for (k, t) in self.tep.iter().enumerate() {
            bao(&format!("Đang ghi {t} ({}/{})", k + 1, self.tep.len()));
            let rel = format!("{}data/{t}", self.tien_to);
            let mut v = doc_json(&sl.doc_goc(&rel)?)?;
            let mut n = 0;
            di_file(t, &mut v, &mut |khoa| {
                let vi = self.viec.tim(khoa)?;
                n += 1;
                Some(vi)
            });
            if t == "System.json" && font && self.ban == BanRm::Mz {
                if let Some(a) = v["advanced"].as_object_mut() {
                    a.insert(
                        "mainFontFilename".into(),
                        Value::String(TEN_FONT_VIET.into()),
                    );
                }
            }
            if n == 0 && !(t == "System.json" && font) {
                continue;
            }
            sl.ghi(&rel, &serde_json::to_vec(&v)?)?;
            so_cau += n;
            so_tep += 1;
        }
        if font {
            let f = format!("{}fonts/", self.tien_to);
            sl.ghi(&format!("{f}{TEN_FONT_VIET}"), FONT_VIET)?;
            sl.ghi(&format!("{f}OFL_BeVietnamPro.txt"), GIAY_PHEP_FONT)?;
            if self.ban == BanRm::Mv {
                let css = format!(
                    "@font-face {{\n    font-family: GameFont;\n    src: url(\"{TEN_FONT_VIET}\");\n}}\n"
                );
                sl.ghi(&format!("{f}gamefont.css"), css.as_bytes())?;
            }
        }
        self.ket_qua_cai = format!(
            "Đã ghi {so_cau} chỗ chữ vào {so_tep} file{}. Bản gốc ở thư mục {} trong game.",
            if font { " + font tiếng Việt" } else { "" },
            sao_luu_goc::THU_MUC
        );
        Ok(())
    }

    pub fn go(&self) -> Result<usize> {
        sao_luu_goc::go(&self.goc)
    }
}

/// Tên thư mục dữ liệu riêng cho mỗi game (theo tên thư mục game).
pub fn ten_thu_muc(goc: &Path) -> String {
    let t: String = goc
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    if t.is_empty() {
        "game".into()
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ma_hoa_hai_chieu() {
        let s = r"\C[2]Hello\C[0] \N[1]! \{Big\} \. wait\| \> \V[3] gold\\";
        let m = ma_hoa(s);
        assert!(m.contains(r"{\C[2]}") && m.contains(r"{\LB}") && m.contains(r"{\GT}"));
        assert_eq!(giai_ma(&m), s);
        assert!(super::super::viec_dich::the_cua(&m).len() >= 8);
    }

    #[test]
    fn ngat_dong_bo_qua_ma() {
        let d = ngat_dong(r"\C[2]Xin\C[0] chào các bạn rất nhiều nhé", 12);
        assert_eq!(d[0], r"\C[2]Xin\C[0] chào các");
        assert!(d.iter().all(|x| do_rong(x) <= 12));
    }

    fn lenh(code: i64, p: Value) -> Value {
        json!({"code": code, "indent": 0, "parameters": p})
    }

    #[test]
    fn loi_thoai_gop_va_ngat_lai() {
        let mut list = json!([
            lenh(101, json!(["Actor1", 0, 0, 2])),
            lenh(401, json!(["Hello there,"])),
            lenh(401, json!(["\\C[2]friend\\C[0]."])),
            lenh(102, json!([["Yes", "No"], 1, 0, 2, 0])),
            lenh(402, json!([0, "Yes"])),
            lenh(0, json!([])),
        ]);
        let mut thay = Vec::new();
        danh_sach_lenh(&mut list, &mut |k| {
            thay.push(k.to_string());
            None
        });
        assert_eq!(
            thay,
            vec!["Hello there, {\\C[2]}friend{\\C[0]}.", "Yes", "No", "Yes"]
        );
        let dai = "Xin chào {\\C[2]}bạn{\\C[0]} ".to_string() + &"rất ".repeat(20);
        danh_sach_lenh(&mut list, &mut |k| {
            Some(match k {
                "Yes" => "Có".into(),
                "No" => "Không".into(),
                _ => dai.clone(),
            })
        });
        let a = list.as_array().unwrap();
        let so_401 = a.iter().filter(|x| x["code"] == 401).count();
        assert!(so_401 >= 2);
        assert!(a[1]["parameters"][0]
            .as_str()
            .unwrap()
            .starts_with("Xin chào \\C[2]bạn\\C[0]"));
        assert_eq!(a[1 + so_401]["parameters"][0], json!(["Có", "Không"]));
        assert_eq!(a[2 + so_401]["parameters"][1], "Có");
    }

    /// Game MZ mẫu nhỏ: trích → "dịch" → cài (sao lưu + font) → gỡ.
    #[test]
    fn game_mau_mz() {
        let t = tempfile::tempdir().unwrap();
        let g = t.path().join("GameMau");
        std::fs::create_dir_all(g.join("data")).unwrap();
        std::fs::create_dir_all(g.join("js")).unwrap();
        std::fs::write(g.join("js/rmmz_core.js"), "").unwrap();
        let w = |n: &str, v: Value| std::fs::write(g.join("data").join(n), v.to_string()).unwrap();
        w(
            "System.json",
            json!({"gameTitle": "Sample Quest", "currencyUnit": "G",
                "terms": {"basic": ["Level", "Lv"], "commands": ["Fight", null], "params": ["Max HP"],
                          "messages": {"victory": "%1 was victorious!"}},
                "elements": ["", "Fire"], "advanced": {"mainFontFilename": "mplus-1m-regular.woff"}}),
        );
        w(
            "Actors.json",
            json!([null, {"name": "Reid", "nickname": "The Brave", "profile": "A young swordsman."}]),
        );
        w(
            "Items.json",
            json!([null, {"name": "Potion", "description": "Restores 500 HP to one ally."}]),
        );
        w(
            "Map001.json",
            json!({"displayName": "Forest", "events": [null, {"pages": [{"list": [
                lenh(101, json!(["", 0, 0, 2, "Reid"])),
                lenh(401, json!(["Let's go!"])),
                lenh(0, json!([]))]}]}]}),
        );
        std::env::set_var(
            "VIET_HOA_DU_LIEU",
            std::env::temp_dir().join("vh_test_du_lieu"),
        );
        let mut x = RpgMaker::nap(&g, "Sample Quest").unwrap();
        assert_eq!(x.ban, BanRm::Mz);
        assert!(x.cau.contains(&"Let's go!".to_string()));
        assert!(x.cau.contains(&"%1 was victorious!".to_string()));
        assert!(!x.cau.contains(&"Reid".to_string()));
        {
            let mut b = x.viec.bo_nho.lock().unwrap();
            b.insert("Let's go!".into(), "Đi thôi!".into());
            b.insert("Potion".into(), "Thuốc hồi máu".into());
            b.insert("%1 was victorious!".into(), "%1 đã chiến thắng!".into());
        }
        assert_eq!(x.thong_ke().1, 3);
        x.cai(true, &|_| {}).unwrap();
        let doc = |n: &str| -> Value {
            serde_json::from_slice(&std::fs::read(g.join("data").join(n)).unwrap()).unwrap()
        };
        assert_eq!(
            doc("Map001.json")["events"][1]["pages"][0]["list"][1]["parameters"][0],
            "Đi thôi!"
        );
        assert_eq!(doc("Items.json")[1]["name"], "Thuốc hồi máu");
        assert_eq!(
            doc("System.json")["advanced"]["mainFontFilename"],
            TEN_FONT_VIET
        );
        assert!(g.join("fonts").join(TEN_FONT_VIET).is_file());
        assert!(x.da_cai());
        // đọc lại sau khi cài vẫn ra tiếng Anh gốc
        let y = RpgMaker::nap(&g, "Sample Quest").unwrap();
        assert!(y.cau.contains(&"Let's go!".to_string()));
        // cài lần 2 không hỏng bản gốc
        x.cai(false, &|_| {}).unwrap();
        x.go().unwrap();
        assert_eq!(doc("Items.json")[1]["name"], "Potion");
        assert_eq!(
            doc("System.json")["advanced"]["mainFontFilename"],
            "mplus-1m-regular.woff"
        );
        assert!(!g.join("fonts").exists() || !g.join("fonts").join(TEN_FONT_VIET).exists());
        assert!(!x.da_cai());
    }
}
