//! Việt hóa game Ren'Py (visual novel) bằng hệ dịch sẵn có của Ren'Py.
//!
//! - Trích chữ: chạy CHÍNH engine Ren'Py đi kèm game (python trong `lib\`) với một lệnh tạm
//!   `viet_hoa_trich` (file `game\zz_viet_hoa_trich.rpy`, xóa ngay sau khi chạy). Engine tự đọc
//!   .rpy / .rpyc / .rpa nên game chỉ có file biên dịch vẫn lấy được lời thoại; mã câu (identifier)
//!   do Ren'Py tự tính nên khớp 100%.
//! - Ghi: `game\tl\viethoa\viet_hoa.rpy` (khối `translate viethoa <id>:` + `translate viethoa strings:`),
//!   font Việt + `viet_hoa_font.rpy`, và `game\zz_viet_hoa.rpy` bật ngôn ngữ `viethoa`.
//!   Không sửa file nào của game → Gỡ = xóa các file đó (sao_luu_goc ghi lại danh sách).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::sao_luu_goc::{self, SaoLuu, FONT_VIET, GIAY_PHEP_FONT, TEN_FONT_VIET};
use super::viec_dich::{khong_can_dich, BangTen, ViecDich};
use crate::duong_dan;

pub const ENGINE: &str = "renpy";
/// Tên ngôn ngữ dịch trong Ren'Py (thư mục game\tl\viethoa).
pub const NGON_NGU: &str = "viethoa";
const TL: &str = "game/tl/viethoa";
const TEP_TRICH: &str = "zz_viet_hoa_trich.rpy";

/// Lệnh tạm cài vào game để engine xuất lời thoại + chuỗi ra JSON (chạy được cả Python 2 / 3).
const SCRIPT_TRICH: &str = r#"# Tệp tạm của app Việt Hóa (tự xóa sau khi trích chữ).
init 999 python:
    def _viet_hoa_trich():
        import json, os
        ap = renpy.arguments.ArgumentParser(description="Viet Hoa")
        ap.add_argument("ra")
        args = ap.parse_args()
        script = renpy.game.script
        tr = script.translator
        gen = renpy.translation.generation
        tsay = getattr(renpy.ast, "TranslateSay", None)
        khoi = []
        loi = []
        for filename, ds in list(tr.file_translates.items()):
            try:
                fn, common = gen.shorten_filename(filename)
            except Exception:
                fn, common = os.path.basename(filename), False
            if common:
                continue
            for label, t in ds:
                if tsay is not None and isinstance(t, tsay):
                    block = [t]
                else:
                    block = t.block
                chu = []
                def loc(s, chu=chu):
                    chu.append(s)
                    return u"VHMARK%dZ" % (len(chu) - 1)
                mau = []
                for n in block:
                    try:
                        mau.append(n.get_code(loc))
                    except TypeError:
                        mau.append(n.get_code())
                if chu:
                    khoi.append({"id": t.identifier.replace(".", "_"), "tep": fn, "mau": mau, "chu": chu})
        chuoi = []
        try:
            for s in renpy.translation.scanstrings.scan():
                chuoi.append(s.text)
        except Exception as e:
            loi.append("scan: %r" % (e,))
        try:
            nodes = getattr(script, "all_stmts", None) or list(script.namemap.values())
            for n in nodes:
                if isinstance(n, renpy.ast.Menu):
                    for it in n.items:
                        if it[0]:
                            chuoi.append(it[0])
        except Exception as e:
            loi.append("menu: %r" % (e,))
        d = json.dumps({"khoi": khoi, "chuoi": chuoi, "loi": loi,
                        "phien_ban": renpy.version()}, ensure_ascii=True)
        if not isinstance(d, bytes):
            d = d.encode("ascii")
        f = open(args.ra, "wb")
        f.write(d)
        f.close()
        return False
    renpy.arguments.register_command("viet_hoa_trich", _viet_hoa_trich)
"#;

/// Một khối dịch của Ren'Py (thường là một câu thoại).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Khoi {
    pub id: String,
    pub tep: String,
    /// mã câu lệnh, chữ thay bằng VHMARK{n}Z
    pub mau: Vec<String>,
    pub chu: Vec<String>,
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Trich {
    pub khoi: Vec<Khoi>,
    pub chuoi: Vec<String>,
    #[serde(default)]
    pub loi: Vec<String>,
    #[serde(default)]
    pub phien_ban: String,
}

/// Nhận ra game Ren'Py: có `game\` chứa .rpy / .rpyc / .rpa và có engine (`renpy\` hoặc `lib\`).
pub fn nhan_dang(goc: &Path) -> bool {
    let game = goc.join("game");
    if !game.is_dir() || !(goc.join("renpy").is_dir() || goc.join("lib").is_dir()) {
        return false;
    }
    std::fs::read_dir(&game).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.ends_with(".rpy") || n.ends_with(".rpyc") || n.ends_with(".rpa")
        })
    })
}

/// Python của game + file khởi động (.py cùng tên exe). Trả (python, script .py).
pub fn tim_python(goc: &Path) -> Result<(PathBuf, PathBuf)> {
    let mut py: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(goc.join("lib")) {
        let mut ds: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        // ưu tiên py3, 64-bit
        ds.sort_by_key(|p| {
            let n = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            (!n.contains("py3"), !n.contains("64"))
        });
        for d in ds {
            for ten in ["python.exe", "python"] {
                let p = d.join(ten);
                if p.is_file() {
                    let n = d.to_string_lossy().to_lowercase();
                    let hop = if cfg!(windows) {
                        n.contains("windows")
                    } else {
                        !n.contains("windows")
                    };
                    if hop {
                        py.push(p);
                    }
                }
            }
        }
    }
    let python = py
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("không thấy python của Ren'Py trong thư mục lib của game"))?;
    let mut pys: Vec<PathBuf> = std::fs::read_dir(goc)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("py")))
        .collect();
    pys.sort();
    let cung_ten = pys.iter().find(|p| {
        p.file_stem()
            .is_some_and(|s| goc.join(s).with_extension("exe").is_file())
    });
    let script = cung_ten
        .or_else(|| {
            pys.iter()
                .find(|p| std::fs::read_to_string(p).is_ok_and(|s| s.contains("renpy")))
        })
        .cloned()
        .ok_or_else(|| anyhow!("không thấy file .py khởi động Ren'Py cạnh exe của game"))?;
    Ok((python, script))
}

/// Chạy engine của game để trích chữ ra `ra` (JSON).
pub fn trich(goc: &Path, ra: &Path, dung: &AtomicBool, bao: &dyn Fn(&str)) -> Result<Trich> {
    let (python, script) = tim_python(goc)?;
    let tam = goc.join("game").join(TEP_TRICH);
    std::fs::write(&tam, SCRIPT_TRICH).context("ghi file tạm vào thư mục game")?;
    let thu_luu = tempfile::tempdir()?;
    let _ = std::fs::remove_file(ra);
    let kq = (|| -> Result<()> {
        let mut c = Command::new(&python);
        c.arg("-EO")
            .arg(&script)
            .arg(goc)
            .arg("viet_hoa_trich")
            .arg(ra)
            .arg("--savedir")
            .arg(thu_luu.path())
            .current_dir(goc)
            .env("SDL_VIDEODRIVER", "dummy")
            .env("SDL_AUDIODRIVER", "dummy")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        bao("Đang chạy engine Ren'Py của game để đọc lời thoại (lần đầu có thể 1–5 phút)...");
        let mut p = c
            .spawn()
            .with_context(|| format!("chạy {}", python.display()))?;
        let bat_dau = Instant::now();
        loop {
            if let Some(st) = p.try_wait()? {
                if !st.success() && !ra.is_file() {
                    bail!("engine Ren'Py thoát lỗi ({st}). {}", loi_renpy(goc));
                }
                break;
            }
            if dung.load(Ordering::SeqCst) || bat_dau.elapsed() > Duration::from_secs(20 * 60) {
                let _ = p.kill();
                bail!("đã dừng đọc chữ");
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&tam);
    let _ = std::fs::remove_file(tam.with_extension("rpyc"));
    kq?;
    let b =
        std::fs::read(ra).map_err(|_| anyhow!("engine không xuất được chữ. {}", loi_renpy(goc)))?;
    let t: Trich = serde_json::from_slice(&b).context("đọc kết quả trích chữ")?;
    for l in &t.loi {
        duong_dan::nhat_ky(&format!("Ren'Py trích chữ: {l}"));
    }
    Ok(t)
}

/// Dòng cuối của traceback.txt / errors.txt / log.txt Ren'Py ghi ra.
fn loi_renpy(goc: &Path) -> String {
    for t in ["traceback.txt", "errors.txt", "log.txt"] {
        if let Ok(s) = std::fs::read_to_string(goc.join(t)) {
            let d: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
            if !d.is_empty() {
                return format!("{t}: {}", d[d.len().saturating_sub(3)..].join(" | "));
            }
        }
    }
    String::new()
}

// ---------------- mã hóa chữ ----------------

/// `[ten]` (biến) → `{[ten]}` để máy dịch giữ nguyên như thẻ `{b}`.
pub fn ma_hoa(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"\[\[|\[[^\[\]{}]*\]").unwrap());
    r.replace_all(s, |c: &regex::Captures| {
        if &c[0] == "[[" {
            "[[".to_string()
        } else {
            format!("{{{}}}", &c[0])
        }
    })
    .into_owned()
}

pub fn giai_ma(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"\{(\[[^\[\]{}]*\])\}").unwrap());
    r.replace_all(s, "$1").into_owned()
}

/// Chuỗi trong lời thoại (giống renpy.translation.encode_say_string).
fn chuoi_thoai(s: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"  ").unwrap());
    let mut x = s
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('"', "\\\"");
    // khoảng trắng liền nhau: Ren'Py gộp, nên viết "\ "
    while r.is_match(&x) {
        x = x.replace("  ", " \\ ");
    }
    format!("\"{x}\"")
}

/// Chuỗi trong old / new (giống renpy.translation.quote_unicode).
fn chuoi_strings(s: &str) -> String {
    let x = s
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t");
    format!("\"{x}\"")
}

/// Nội dung tl\viethoa\viet_hoa.rpy. `tra`: câu gốc → bản Việt (chữ thật, chưa mã hóa). Trả (nội dung, số chỗ đã dịch).
pub fn tao_tl(t: &Trich, tra: &dyn Fn(&str) -> Option<String>) -> (String, usize) {
    let mut s = String::from(
        "\u{feff}# Bản Việt hóa do app Việt Hóa tạo – gỡ bằng nút \"Gỡ Việt hóa\" trong app.\n\n",
    );
    let mut n = 0;
    let mut id_da = HashSet::new();
    for k in &t.khoi {
        if !id_da.insert(k.id.as_str()) {
            continue;
        }
        let vi: Vec<Option<String>> = k.chu.iter().map(|c| tra(c)).collect();
        if vi.iter().all(Option::is_none) {
            continue;
        }
        s += &format!("# {}\ntranslate {NGON_NGU} {}:\n", k.tep, k.id);
        for m in &k.mau {
            let mut dong = m.clone();
            for (i, c) in k.chu.iter().enumerate() {
                let goc = format!("\"VHMARK{i}Z\"");
                if dong.contains(&goc) {
                    let chu = vi[i].as_deref().unwrap_or(c);
                    dong = dong.replace(&goc, &chuoi_thoai(chu));
                }
            }
            s += &format!("    {dong}\n");
        }
        s += "\n";
        n += vi.iter().flatten().count();
    }
    let mut da = HashSet::new();
    let mut strings = String::new();
    for c in &t.chuoi {
        if !da.insert(c.as_str()) {
            continue;
        }
        if let Some(v) = tra(c).filter(|v| v != c) {
            strings += &format!(
                "    old {}\n    new {}\n\n",
                chuoi_strings(c),
                chuoi_strings(&v)
            );
            n += 1;
        }
    }
    if !strings.is_empty() {
        s += &format!("translate {NGON_NGU} strings:\n\n{strings}");
    }
    (s, n)
}

fn tep_font() -> String {
    format!(
        "\u{feff}# Font tiếng Việt cho bản Việt hóa (app Việt Hóa).\n\
translate {NGON_NGU} python:\n\
    _vh_font = \"tl/{NGON_NGU}/{TEN_FONT_VIET}\"\n\
    try:\n\
        for _vh_k in list(gui.__dict__.keys()):\n\
            if _vh_k.endswith(\"_font\") and isinstance(getattr(gui, _vh_k), (str, type(u\"\"))):\n\
                setattr(gui, _vh_k, _vh_font)\n\
    except Exception:\n\
        pass\n\n\
translate {NGON_NGU} style default:\n\
    font \"tl/{NGON_NGU}/{TEN_FONT_VIET}\"\n"
    )
}

fn tep_bat() -> String {
    format!(
        "# Bật bản Việt hóa (app Việt Hóa). Xóa file này = game trở lại tiếng Anh.\n\
init 1999 python:\n\
    config.language = \"{NGON_NGU}\"\n"
    )
}

const HUONG_DAN: &str = "Bạn là dịch giả chuyên Việt hóa visual novel (Ren'Py).
- Dịch tiếng Anh sang tiếng Việt tự nhiên như tiểu thuyết / phim; xưng hô hợp ngữ cảnh và quan hệ nhân vật.
- Giữ NGUYÊN mọi thẻ {...} (vd {b}, {/i}, {w}, {color=#f00}, {[name]}): không dịch, không thêm, không bớt, đặt đúng chỗ tương ứng.
- Giữ nguyên tên nhân vật, địa danh, tên riêng.
- Menu, nút bấm: ngắn gọn. Giữ nguyên số, ký hiệu, xuống dòng. Chuỗi không có gì để dịch: trả lại y nguyên.";

pub struct RenPy {
    pub goc: PathBuf,
    pub ten_game: String,
    pub trich: Trich,
    /// câu (đã mã hóa, không trùng)
    pub cau: Vec<String>,
    pub viec: ViecDich,
    pub ket_qua_cai: String,
}

impl RenPy {
    fn thu_muc_du_lieu(goc: &Path) -> PathBuf {
        duong_dan::viet_hoa_game().join(format!("renpy_{}", super::rpg_maker::ten_thu_muc(goc)))
    }

    /// Đọc chữ: dùng bản trích đã lưu, hoặc chạy engine (`doc_lai` hoặc chưa có).
    pub fn nap(
        goc: &Path,
        ten_game: &str,
        doc_lai: bool,
        dung: &AtomicBool,
        bao: &dyn Fn(&str),
    ) -> Result<Self> {
        if !nhan_dang(goc) {
            bail!("không thấy thư mục game\\ có .rpy / .rpyc / .rpa của Ren'Py");
        }
        let thu_muc = Self::thu_muc_du_lieu(goc);
        std::fs::create_dir_all(&thu_muc)?;
        let tep = thu_muc.join("trich.json");
        let da_luu: Option<Trich> = if doc_lai {
            None
        } else {
            std::fs::read(&tep)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
        };
        let trich = match da_luu {
            Some(t) => t,
            None => trich(goc, &tep, dung, bao)?,
        };
        let mut cau = Vec::new();
        let mut da = HashSet::new();
        for c in trich.khoi.iter().flat_map(|k| &k.chu).chain(&trich.chuoi) {
            let m = ma_hoa(c);
            if !khong_can_dich(&m) && da.insert(m.clone()) {
                cau.push(m);
            }
        }
        // tên người nói ("Eileen" "..." hoặc define e = Character("Eileen")) không có ở đây; giữ tên viết hoa ngắn
        let mut viec = ViecDich::moi(
            thu_muc,
            &format!("{HUONG_DAN}\n- Game: {ten_game} (visual novel Ren'Py)."),
            BangTen::tao(trich.chuoi.iter().map(String::as_str)),
        );
        viec.ten_game = crate::kho_kien_thuc::ten_game(super::tim_game::LoaiGame::Khac, ten_game);
        Ok(Self {
            goc: goc.to_path_buf(),
            ten_game: ten_game.to_string(),
            trich,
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

    /// Ghi thư mục tl\viethoa + bật ngôn ngữ. `font`: kèm font Việt.
    pub fn cai(&mut self, font: bool) -> Result<()> {
        let mut sl = SaoLuu::mo(&self.goc, ENGINE)?;
        sl.tao_thu_muc(TL)?;
        let viec = &self.viec;
        let (nd, n) = tao_tl(&self.trich, &|c| viec.tim(&ma_hoa(c)).map(|v| giai_ma(&v)));
        if n == 0 {
            bail!("chưa có câu nào đã dịch");
        }
        sl.ghi(&format!("{TL}/viet_hoa.rpy"), nd.as_bytes())?;
        if font {
            sl.ghi(&format!("{TL}/{TEN_FONT_VIET}"), FONT_VIET)?;
            sl.ghi(&format!("{TL}/OFL_BeVietnamPro.txt"), GIAY_PHEP_FONT)?;
            sl.ghi(&format!("{TL}/viet_hoa_font.rpy"), tep_font().as_bytes())?;
        } else {
            // bỏ font của lần cài trước
            for t in [TEN_FONT_VIET, "viet_hoa_font.rpy", "viet_hoa_font.rpyc"] {
                let _ = std::fs::remove_file(sao_luu_goc::noi(&self.goc, &format!("{TL}/{t}")));
            }
        }
        sl.ghi("game/zz_viet_hoa.rpy", tep_bat().as_bytes())?;
        self.ket_qua_cai = format!(
            "Đã ghi {n} câu vào game\\tl\\{NGON_NGU}{}. Không sửa file gốc nào của game.",
            if font { " + font tiếng Việt" } else { "" }
        );
        Ok(())
    }

    pub fn go(&self) -> Result<usize> {
        sao_luu_goc::go(&self.goc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ma_hoa_bien() {
        let s = "Hi [player_name], {b}look{/b} [[not var]!";
        let m = ma_hoa(s);
        assert_eq!(m, "Hi {[player_name]}, {b}look{/b} [[not var]!");
        assert_eq!(giai_ma(&m), s);
    }

    #[test]
    fn tl_dung_dinh_dang() {
        let t = Trich {
            khoi: vec![
                Khoi {
                    id: "start_636ae3f5".into(),
                    tep: "script.rpy".into(),
                    mau: vec!["e \"VHMARK0Z\" with dissolve".into()],
                    chu: vec!["Hello, \"friend\".".into()],
                },
                Khoi {
                    id: "start_aaaa0000".into(),
                    tep: "script.rpy".into(),
                    mau: vec!["\"VHMARK0Z\"".into()],
                    chu: vec!["Untranslated".into()],
                },
            ],
            chuoi: vec!["Start".into(), "Start".into(), "Quit".into()],
            ..Default::default()
        };
        let (s, n) = tao_tl(&t, &|c| match c {
            "Hello, \"friend\"." => Some("Chào  \"bạn\".\nỪ".into()),
            "Start" => Some("Bắt đầu".into()),
            _ => None,
        });
        assert_eq!(n, 2);
        assert!(s.contains(
            "translate viethoa start_636ae3f5:\n    e \"Chào \\ \\\"bạn\\\".\\nỪ\" with dissolve\n"
        ));
        assert!(!s.contains("start_aaaa0000"));
        assert_eq!(s.matches("old \"Start\"").count(), 1);
        assert!(s.contains("    new \"Bắt đầu\""));
        assert!(!s.contains("Quit"));
    }

    /// Cài / gỡ trên thư mục game giả (không chạy engine).
    #[test]
    fn cai_go() {
        let t = tempfile::tempdir().unwrap();
        let g = t.path().join("VN");
        std::fs::create_dir_all(g.join("game")).unwrap();
        std::fs::create_dir_all(g.join("renpy")).unwrap();
        std::fs::write(g.join("game/script.rpyc"), b"x").unwrap();
        assert!(nhan_dang(&g));
        std::env::set_var(
            "VIET_HOA_DU_LIEU",
            std::env::temp_dir().join("vh_test_du_lieu"),
        );
        let thu = RenPy::thu_muc_du_lieu(&g);
        std::fs::create_dir_all(&thu).unwrap();
        let tr = Trich {
            khoi: vec![Khoi {
                id: "start_1".into(),
                tep: "script.rpy".into(),
                mau: vec!["e \"VHMARK0Z\"".into()],
                chu: vec!["Hello [name]!".into()],
            }],
            chuoi: vec!["Start".into()],
            ..Default::default()
        };
        std::fs::write(thu.join("trich.json"), serde_json::to_vec(&tr).unwrap()).unwrap();
        let mut x = RenPy::nap(&g, "VN", false, &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!(x.cau, vec!["Hello {[name]}!", "Start"]);
        x.viec
            .bo_nho
            .lock()
            .unwrap()
            .insert("Hello {[name]}!".into(), "Chào {[name]}!".into());
        x.cai(true).unwrap();
        let tl = std::fs::read_to_string(g.join("game/tl/viethoa/viet_hoa.rpy")).unwrap();
        assert!(tl.contains("    e \"Chào [name]!\"\n"));
        assert!(g.join("game/tl/viethoa").join(TEN_FONT_VIET).is_file());
        assert!(g.join("game/zz_viet_hoa.rpy").is_file());
        std::fs::write(g.join("game/zz_viet_hoa.rpyc"), b"c").unwrap();
        x.go().unwrap();
        assert!(!g.join("game/tl").join("viethoa").exists());
        assert!(!g.join("game/zz_viet_hoa.rpy").exists());
        assert!(!g.join("game/zz_viet_hoa.rpyc").exists());
        assert!(g.join("game/script.rpyc").is_file());
    }
}
