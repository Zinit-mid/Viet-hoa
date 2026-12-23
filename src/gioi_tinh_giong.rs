//! Kiểm tra giới tính người nói bằng GIỌNG THẬT trong phim, rồi sửa nhãn "Nam n" / "Nữ n" mà AI chữ đã đoán.
//!
//! Hai cách đo độc lập rồi đối chiếu:
//! 1. Cao độ F0 (tự tương quan, `cd_giong::cao_do`): từ 175 Hz là nữ, đến 160 Hz là nam, khoảng giữa không kết luận.
//! 2. Mô hình ECAPA nhận giới tính (moorlee/gender-voice-classifier-ecapa, `scripts\gioi_tinh_giong.py`).
//!
//! Hai cách cùng ra một giới tính thì tin giọng thật và sửa nhãn. Hai cách bất đồng thì GIỮ nhãn của AI chữ và
//! báo để người dùng tự xem lại. Không đo được (câu quá ngắn, thiếu thư viện) thì cũng giữ nguyên nhãn.

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, Result};

use crate::duong_dan;

/// Commit cố định của mô hình trên Hugging Face (không tự nhận bản mới).
const MO_HINH_REV: &str = "d90363027755e50dcdeb33701419261e1dd9a6c3";
/// Câu ngắn hơn mức này (giây) thì không đo: giọng quá ít để kết luận.
const NGAN_NHAT: f64 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gt {
    Nam,
    Nu,
}

/// Số đo của một dòng thoại.
#[derive(Clone, Copy, Default, Debug)]
pub struct DacTrung {
    /// cao độ trung vị (Hz)
    pub f0: Option<f64>,
    /// xác suất là giọng nữ do mô hình ECAPA cho (0..1)
    pub p_nu: Option<f64>,
    /// độ dài câu (giây)
    pub dai: f64,
}

/// Giới tính ghi trong nhãn: "Nam 1" → Nam, "Nữ 2" → Nu; "Trẻ em", "Kể chuyện"… → None.
pub fn gt_nhan(nhan: &str) -> Option<Gt> {
    let l = nhan.trim().to_lowercase();
    if l.starts_with("nam") {
        Some(Gt::Nam)
    } else if l.starts_with("nữ") || l.starts_with("nu ") || l == "nu" {
        Some(Gt::Nu)
    } else {
        None
    }
}

fn gt_f0(f: f64) -> Option<Gt> {
    if f >= 175.0 {
        Some(Gt::Nu)
    } else if f <= 160.0 {
        Some(Gt::Nam)
    } else {
        None
    }
}

fn gt_p(p: f64) -> Option<Gt> {
    if p >= 0.6 {
        Some(Gt::Nu)
    } else if p <= 0.4 {
        Some(Gt::Nam)
    } else {
        None
    }
}

fn trung_vi(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Nhãn mới cho giới tính `g`: số lớn nhất đang dùng + 1 ("Nữ 1" có rồi thì ra "Nữ 2").
fn nhan_moi(dang_dung: &[String], g: Gt) -> String {
    let (tien, dau) = match g {
        Gt::Nam => ("Nam", "nam"),
        Gt::Nu => ("Nữ", "nữ"),
    };
    let so = dang_dung
        .iter()
        .filter(|n| n.trim().to_lowercase().starts_with(dau))
        .filter_map(|n| n.chars().find_map(|c| c.to_digit(10)))
        .max()
        .unwrap_or(0);
    format!("{tien} {}", so + 1)
}

/// Kết quả sửa nhãn.
#[derive(Default, Debug)]
pub struct Bao {
    /// (nhãn cũ, nhãn mới): đổi cả nhân vật
    pub doi_nhan: Vec<(String, String)>,
    /// số dòng lẻ bị chuyển sang nhân vật khác giới
    pub doi_dong: usize,
    /// nhãn mà F0 và mô hình bất đồng (giữ nhãn AI chữ)
    pub bat_dong: Vec<String>,
    /// nhãn không đo được
    pub khong_do: Vec<String>,
}

impl Bao {
    pub fn tom_tat(&self) -> String {
        let mut s = String::new();
        if self.doi_nhan.is_empty() && self.doi_dong == 0 {
            s += "Nghe giọng thật: không thấy chỗ nào sai giới tính.";
        } else {
            s += "Nghe giọng thật đã sửa:";
            for (a, b) in &self.doi_nhan {
                s += &format!(" {a} → {b};");
            }
            if self.doi_dong > 0 {
                s += &format!(" {} dòng lẻ chuyển sang người khác giới;", self.doi_dong);
            }
        }
        if !self.bat_dong.is_empty() {
            s += &format!(
                "\n⚠ Hai cách đo bất đồng ở: {} – giữ nhãn AI chữ, bạn nghe lại và sửa tay nếu sai.",
                self.bat_dong.join(", ")
            );
        }
        if !self.khong_do.is_empty() {
            s += &format!("\nKhông đủ giọng để đo: {}.", self.khong_do.join(", "));
        }
        s
    }
}

/// Sửa nhãn theo số đo. Mức nhân vật: cả nhãn đổi giới tính khi giọng thật chắc chắn khác. Mức dòng: một câu
/// mô hình rất chắc (≥92% / ≤8%), F0 không phản đối, dài ≥1,5 giây thì chuyển sang nhân vật cùng giới với giọng.
pub fn sua_nhan(nhan: &mut [String], dt: &[DacTrung]) -> Bao {
    let n = nhan.len().min(dt.len());
    let mut bao = Bao::default();
    let mut ten: Vec<String> = Vec::new();
    for l in &nhan[..n] {
        if gt_nhan(l).is_some() && !ten.contains(l) {
            ten.push(l.clone());
        }
    }
    for cu in ten.clone() {
        let dong: Vec<usize> = (0..n).filter(|&i| nhan[i] == cu).collect();
        let mut f0: Vec<f64> = dong.iter().filter_map(|&i| dt[i].f0).collect();
        let p: Vec<f64> = dong.iter().filter_map(|&i| dt[i].p_nu).collect();
        let gf = (f0.len() >= 3).then(|| trung_vi(&mut f0)).and_then(gt_f0);
        let gp = (p.len() >= 2)
            .then(|| p.iter().sum::<f64>() / p.len() as f64)
            .and_then(gt_p);
        let nghe = match (gf, gp) {
            (Some(a), Some(b)) if a == b => Some(a),
            (Some(_), Some(_)) => {
                bao.bat_dong.push(cu.clone());
                None
            }
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => {
                bao.khong_do.push(cu.clone());
                None
            }
        };
        if let Some(g) = nghe {
            if Some(g) != gt_nhan(&cu) {
                let dang: Vec<String> = nhan[..n].to_vec();
                let moi = nhan_moi(&dang, g);
                for &i in &dong {
                    nhan[i] = moi.clone();
                }
                bao.doi_nhan.push((cu, moi));
            }
        }
    }
    // mức dòng
    for i in 0..n {
        let Some(lg) = gt_nhan(&nhan[i]) else {
            continue;
        };
        let Some(p) = dt[i].p_nu else {
            continue;
        };
        let manh = if p >= 0.92 {
            Gt::Nu
        } else if p <= 0.08 {
            Gt::Nam
        } else {
            continue;
        };
        if manh == lg || dt[i].dai < 1.5 || dt[i].f0.and_then(gt_f0).is_some_and(|g| g != manh) {
            continue;
        }
        // nhân vật cùng giới nhiều dòng nhất
        let mut dem: Vec<(String, usize)> = Vec::new();
        for l in &nhan[..n] {
            if gt_nhan(l) == Some(manh) {
                match dem.iter_mut().find(|(t, _)| t == l) {
                    Some(d) => d.1 += 1,
                    None => dem.push((l.clone(), 1)),
                }
            }
        }
        let dich = dem
            .into_iter()
            .max_by_key(|(_, c)| *c)
            .map(|(t, _)| t)
            .unwrap_or_else(|| nhan_moi(&nhan[..n], manh));
        nhan[i] = dich;
        bao.doi_dong += 1;
    }
    bao
}

// ===== Phần chạy thật: tách tiếng, đo F0, gọi mô hình ECAPA =====

fn an(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Tách tiếng của phim ra mono 16 kHz, 16 bit, ghi vào `ra` (không header).
fn tach_tieng(phim: &Path, ra: &Path) -> Result<()> {
    let mut c = Command::new(crate::video_studio::tim_ffmpeg());
    let ok = an(&mut c)
        .args(["-nostdin", "-y", "-v", "error", "-i"])
        .arg(phim)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le"])
        .arg(ra)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    if !ok || !ra.is_file() {
        bail!("không tách được tiếng của phim (FFmpeg lỗi)");
    }
    Ok(())
}

/// Chạy script ECAPA. Ok(Some(p_nu từng dòng)); thiếu thư viện thì Ok(None) kèm lý do.
fn chay_ecapa(
    py: &Path,
    tm: &Path,
    raw: &Path,
    doan: &[(f64, f64)],
    bao: &dyn Fn(&str),
) -> Result<std::result::Result<Vec<Option<f64>>, String>> {
    let kb = duong_dan::goc().join("scripts").join("gioi_tinh_giong.py");
    if !kb.is_file() {
        return Ok(Err(format!("thiếu {}", kb.display())));
    }
    let mut dll = vec![py
        .parent()
        .unwrap_or(Path::new("."))
        .join("Lib")
        .join("site-packages")
        .join("torch")
        .join("lib")];
    dll.push(duong_dan::cong_cu().join("com.vieneu.app/gpu/venv/Lib/site-packages/torch/lib"));
    dll.push(duong_dan::goc().join("com.vieneu.app/gpu/venv/Lib/site-packages/torch/lib"));
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dll.push(
            std::path::PathBuf::from(l).join("com.vieneu.app/gpu/venv/Lib/site-packages/torch/lib"),
        );
    }
    let cfg = serde_json::json!({
        "raw": raw.to_string_lossy(),
        "doan": doan.iter().map(|(a, b)| [a, b]).collect::<Vec<_>>(),
        "dll": dll.iter().map(|d| d.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "cache": tm.join("_mo_hinh_gioi_tinh").to_string_lossy(),
        "rev": MO_HINH_REV,
        "ngan_nhat": NGAN_NHAT,
    });
    let vj = tm.join("gioi_tinh_viec.json");
    std::fs::write(&vj, serde_json::to_vec(&cfg)?)?;
    let mut thu_lai = true;
    loop {
        let mut c = Command::new(py);
        c.arg("-I")
            .arg(&kb)
            .arg(&vj)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .env("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
            .env_remove("PYTHONPATH")
            .env_remove("PYTHONHOME")
            .current_dir(tm);
        let o = an(&mut c).stdin(Stdio::null()).output()?;
        let ra = String::from_utf8_lossy(&o.stdout).into_owned();
        if o.status.code() == Some(5) && thu_lai {
            // thiếu thư viện: cài một lần rồi chạy lại
            thu_lai = false;
            bao("Lần đầu: đang cài thư viện nhận giới tính từ giọng (speechbrain…), chờ vài phút...");
            let mut p = Command::new(py);
            an(&mut p)
                .args([
                    "-m",
                    "pip",
                    "install",
                    "--no-warn-script-location",
                    "--disable-pip-version-check",
                    "speechbrain",
                    "scikit-learn",
                    "joblib",
                    "huggingface_hub",
                ])
                .env_remove("PYTHONPATH")
                .env_remove("PYTHONHOME")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if !p.status()?.success() {
                return Ok(Err("không cài được thư viện nhận giới tính từ giọng".into()));
            }
            continue;
        }
        if !o.status.success() {
            let loi = String::from_utf8_lossy(&o.stderr);
            let cuoi: Vec<&str> = ra
                .lines()
                .rev()
                .take(1)
                .chain(loi.lines().rev().take(2))
                .collect();
            return Ok(Err(format!("mô hình giọng lỗi: {}", cuoi.join(" | "))));
        }
        let mut kq: Vec<Option<f64>> = vec![None; doan.len()];
        for d in ra.lines() {
            let mut t = d.split_whitespace();
            if t.next() == Some("P") {
                if let (Some(i), Some(p)) = (
                    t.next().and_then(|x| x.parse::<usize>().ok()),
                    t.next().and_then(|x| x.parse::<f64>().ok()),
                ) {
                    if i < kq.len() {
                        kq[i] = Some(p);
                    }
                }
            }
        }
        return Ok(Ok(kq));
    }
}

/// Đo giọng thật của từng dòng (`doan` = (bắt đầu, kết thúc) giây) rồi sửa `nhan`. Trả bản tóm tắt để hiện.
pub fn kiem_tra(
    phim: &Path,
    tm: &Path,
    doan: &[(f64, f64)],
    nhan: &mut [String],
    bao: &dyn Fn(&str),
) -> Result<String> {
    if doan.len() != nhan.len() {
        bail!("số dòng không khớp");
    }
    std::fs::create_dir_all(tm)?;
    bao("Đang tách tiếng phim để nghe giọng nam / nữ...");
    let raw = tm.join("gioi_tinh_16k.raw");
    tach_tieng(phim, &raw)?;
    let byte = std::fs::read(&raw)?;
    let mau: Vec<f32> = byte
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect();
    bao("Đang đo cao độ giọng từng câu...");
    let mut dt: Vec<DacTrung> = doan
        .iter()
        .map(|&(a, b)| {
            let (i, j) = (
                (a.max(0.0) * 16000.0) as usize,
                ((b * 16000.0) as usize).min(mau.len()),
            );
            let dai = (b - a).max(0.0);
            let f0 = if dai >= NGAN_NHAT && i < j {
                crate::viet_hoa::cd_giong::cao_do(&mau[i..j], 16000)
            } else {
                None
            };
            DacTrung {
                f0,
                p_nu: None,
                dai,
            }
        })
        .collect();
    drop(mau);
    let mut ghi_chu = String::new();
    match duong_dan::python() {
        None => ghi_chu = "Chưa có Python riêng nên chỉ đo cao độ.".into(),
        Some(py) => {
            bao("Đang cho AI nghe giọng từng câu (mô hình nhận giới tính)...");
            match chay_ecapa(&py, tm, &raw, doan, bao)? {
                Ok(p) => {
                    for (d, p) in dt.iter_mut().zip(p) {
                        d.p_nu = p;
                    }
                }
                Err(e) => {
                    ghi_chu = format!("Mô hình nghe giọng không chạy được ({e}) – chỉ dùng cao độ.")
                }
            }
        }
    }
    let _ = std::fs::remove_file(&raw);
    let ket = sua_nhan(nhan, &dt);
    let mut s = ket.tom_tat();
    if !ghi_chu.is_empty() {
        s = format!("{ghi_chu}\n{s}");
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(f0: f64, p: f64, dai: f64) -> DacTrung {
        DacTrung {
            f0: Some(f0),
            p_nu: Some(p),
            dai,
        }
    }

    fn nh(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn doc_nhan() {
        assert_eq!(gt_nhan("Nam 1"), Some(Gt::Nam));
        assert_eq!(gt_nhan("Nữ 2"), Some(Gt::Nu));
        assert_eq!(gt_nhan("Trẻ em"), None);
        assert_eq!(gt_nhan("Kể chuyện"), None);
        assert_eq!(nhan_moi(&nh(&["Nữ 1", "Nam 3"]), Gt::Nu), "Nữ 2");
        assert_eq!(nhan_moi(&nh(&["Nam 3"]), Gt::Nu), "Nữ 1");
    }

    #[test]
    fn doi_ca_nhan_vat_khi_hai_cach_cung_noi_nu() {
        let mut n = nh(&["Nam 1", "Nam 1", "Nam 1", "Nữ 1", "Kể chuyện"]);
        let d = vec![
            dt(220.0, 0.97, 2.0),
            dt(210.0, 0.95, 2.0),
            dt(230.0, 0.9, 2.0),
            dt(225.0, 0.96, 2.0),
            dt(120.0, 0.02, 2.0),
        ];
        let b = sua_nhan(&mut n, &d);
        assert_eq!(n[0], "Nữ 2");
        assert_eq!(n[2], "Nữ 2");
        assert_eq!(n[3], "Nữ 1");
        assert_eq!(n[4], "Kể chuyện");
        assert_eq!(b.doi_nhan, vec![("Nam 1".to_string(), "Nữ 2".to_string())]);
    }

    #[test]
    fn bat_dong_thi_giu_nhan_ai_chu() {
        let mut n = nh(&["Nam 1", "Nam 1", "Nam 1"]);
        let d = vec![dt(200.0, 0.1, 2.0); 3];
        let b = sua_nhan(&mut n, &d);
        assert_eq!(n, nh(&["Nam 1", "Nam 1", "Nam 1"]));
        assert_eq!(b.bat_dong, vec!["Nam 1".to_string()]);
        assert!(b.tom_tat().contains("bất đồng"));
    }

    #[test]
    fn khong_du_giong_thi_giu_nguyen() {
        let mut n = nh(&["Nữ 1", "Nữ 1"]);
        let d = vec![DacTrung::default(); 2];
        let b = sua_nhan(&mut n, &d);
        assert_eq!(n, nh(&["Nữ 1", "Nữ 1"]));
        assert_eq!(b.khong_do, vec!["Nữ 1".to_string()]);
    }

    #[test]
    fn dong_le_chuyen_sang_nguoi_cung_gioi() {
        let mut n = nh(&["Nam 1", "Nam 1", "Nam 1", "Nam 1", "Nam 1", "Nữ 1"]);
        let mut d = vec![dt(120.0, 0.03, 2.0); 5];
        d[4] = dt(230.0, 0.97, 2.0); // một câu giọng nữ lẫn trong nhãn Nam 1
        d.push(dt(220.0, 0.95, 2.0));
        let b = sua_nhan(&mut n, &d);
        assert_eq!(n[4], "Nữ 1");
        assert_eq!(n[0], "Nam 1");
        assert_eq!(b.doi_dong, 1);
        // câu ngắn thì không chuyển
        let mut n2 = nh(&["Nam 1", "Nam 1", "Nam 1", "Nữ 1"]);
        let mut d2 = vec![dt(120.0, 0.03, 2.0); 3];
        d2[2] = dt(230.0, 0.97, 0.8);
        d2.push(dt(220.0, 0.95, 2.0));
        sua_nhan(&mut n2, &d2);
        assert_eq!(n2[2], "Nam 1");
    }
}
