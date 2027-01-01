//! Dịch offline: chạy scripts\dich_offline.py bằng Python riêng (cong_cu\python),
//! giữ tiến trình sống, gửi / nhận từng dòng JSON. Tiếng Anh → bộ quickmt (nhanh); ngôn ngữ khác → bộ NLLB-200
//! đa ngôn ngữ (chạy song song, tiến trình riêng, chỉ nạp khi cần).

use anyhow::{anyhow, bail, Result};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use crate::duong_dan;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct TienTrinh {
    _con: Child,
    vao: ChildStdin,
    ra: BufReader<ChildStdout>,
}

static TT: Mutex<Option<TienTrinh>> = Mutex::new(None);
static TT_NLLB: Mutex<Option<TienTrinh>> = Mutex::new(None);
static NGUON: Mutex<String> = Mutex::new(String::new());

/// Ngôn ngữ chữ gốc: "en" (hoặc rỗng) = bộ tiếng Anh; mã khác = NLLB.
pub fn dat_nguon(ma: &str) {
    if let Ok(mut n) = NGUON.lock() {
        *n = ma.trim().to_string();
    }
}

fn nguon() -> String {
    NGUON.lock().map(|n| n.clone()).unwrap_or_default()
}

fn dung_nllb() -> Option<&'static str> {
    let n = nguon();
    if n.is_empty() || n == "en" {
        return None;
    }
    ma_nllb(&n)
}

/// Danh sách ngôn ngữ chữ gốc: (mã app, tên hiện, mã NLLB).
pub const NGON_NGU: [(&str, &str, &str); 17] = [
    ("en", "Tiếng Anh (bộ dịch nhanh)", "eng_Latn"),
    ("zh", "Tiếng Trung giản thể", "zho_Hans"),
    ("zh-tw", "Tiếng Trung phồn thể", "zho_Hant"),
    ("ja", "Tiếng Nhật", "jpn_Jpan"),
    ("ko", "Tiếng Hàn", "kor_Hang"),
    ("fr", "Tiếng Pháp", "fra_Latn"),
    ("de", "Tiếng Đức", "deu_Latn"),
    ("es", "Tiếng Tây Ban Nha", "spa_Latn"),
    ("pt", "Tiếng Bồ Đào Nha", "por_Latn"),
    ("it", "Tiếng Ý", "ita_Latn"),
    ("ru", "Tiếng Nga", "rus_Cyrl"),
    ("pl", "Tiếng Ba Lan", "pol_Latn"),
    ("tr", "Tiếng Thổ Nhĩ Kỳ", "tur_Latn"),
    ("th", "Tiếng Thái", "tha_Thai"),
    ("id", "Tiếng Indonesia", "ind_Latn"),
    ("ar", "Tiếng Ả Rập", "arb_Arab"),
    ("hi", "Tiếng Hindi", "hin_Deva"),
];

fn ma_nllb(ma: &str) -> Option<&'static str> {
    NGON_NGU.iter().find(|x| x.0 == ma).map(|x| x.2)
}

pub fn co_the_dung() -> bool {
    if dung_nllb().is_some() {
        return duong_dan::python().is_some() && duong_dan::mo_hinh_nllb().is_some();
    }
    duong_dan::python().is_some() && duong_dan::mo_hinh_offline().is_some()
}

fn khoi_dong_nllb() -> Result<TienTrinh> {
    let py =
        duong_dan::python().ok_or_else(|| anyhow!("Chưa có Python riêng (cong_cu\\python)"))?;
    let mh = duong_dan::mo_hinh_nllb().ok_or_else(|| {
        anyhow!("Chưa có mô hình NLLB (Cài đặt > Công cụ đi kèm > Tải công cụ còn thiếu)")
    })?;
    let script = duong_dan::goc().join("scripts").join("dich_nllb.py");
    let mut con = Command::new(py)
        .arg("-I")
        .arg(script)
        .arg(mh)
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let vao = con
        .stdin
        .take()
        .ok_or_else(|| anyhow!("không mở được stdin"))?;
    let mut ra = BufReader::new(
        con.stdout
            .take()
            .ok_or_else(|| anyhow!("không mở được stdout"))?,
    );
    let mut dong = String::new();
    ra.read_line(&mut dong)?;
    if !dong.starts_with("SAN_SANG") {
        bail!("Dịch NLLB không khởi động được");
    }
    Ok(TienTrinh { _con: con, vao, ra })
}

fn dich_lo_nllb(cac_cau: &[String], src: &str) -> Result<Vec<String>> {
    let mut khoa = TT_NLLB.lock().map_err(|_| anyhow!("khóa hỏng"))?;
    if khoa.is_none() {
        *khoa = Some(khoi_dong_nllb()?);
    }
    let tt = khoa.as_mut().unwrap();
    let kq = (|| -> Result<Vec<String>> {
        writeln!(
            tt.vao,
            "{}",
            serde_json::json!({"src": src, "cau": cac_cau})
        )?;
        tt.vao.flush()?;
        let mut dong = String::new();
        if tt.ra.read_line(&mut dong)? == 0 {
            bail!("Tiến trình dịch NLLB đã tắt");
        }
        let v: serde_json::Value = serde_json::from_str(&dong)?;
        if let Some(loi) = v.get("loi") {
            bail!("Dịch NLLB lỗi: {loi}");
        }
        Ok(serde_json::from_value(v)?)
    })();
    if kq.is_err() {
        *khoa = None;
    }
    kq
}

fn khoi_dong() -> Result<TienTrinh> {
    let py =
        duong_dan::python().ok_or_else(|| anyhow!("Chưa có Python riêng (cong_cu\\python)"))?;
    let mh =
        duong_dan::mo_hinh_offline().ok_or_else(|| anyhow!("Chưa có mô hình quickmt-en-vi"))?;
    let script = duong_dan::goc().join("scripts").join("dich_offline.py");
    let mut con = Command::new(py)
        .arg("-I")
        .arg(script)
        .arg(mh)
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let vao = con
        .stdin
        .take()
        .ok_or_else(|| anyhow!("không mở được stdin"))?;
    let mut ra = BufReader::new(
        con.stdout
            .take()
            .ok_or_else(|| anyhow!("không mở được stdout"))?,
    );
    let mut dong = String::new();
    ra.read_line(&mut dong)?;
    if !dong.starts_with("SAN_SANG") {
        let mut err_msg = String::new();
        if let Some(mut se) = con.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut se, &mut err_msg);
        }
        let chi_tiet = err_msg
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        if chi_tiet.is_empty() {
            bail!("Dịch offline không khởi động được (thử Cài đặt → Tải công cụ còn thiếu)");
        } else {
            bail!("Dịch offline không khởi động được: {chi_tiet}");
        }
    }
    Ok(TienTrinh { _con: con, vao, ra })
}

pub fn dich_lo(cac_cau: &[String]) -> Result<Vec<String>> {
    if let Some(src) = dung_nllb() {
        return dich_lo_nllb(cac_cau, src);
    }
    let mut khoa = TT.lock().map_err(|_| anyhow!("khóa hỏng"))?;
    if khoa.is_none() {
        *khoa = Some(khoi_dong()?);
    }
    let tt = khoa.as_mut().unwrap();
    let kq = (|| -> Result<Vec<String>> {
        writeln!(tt.vao, "{}", serde_json::to_string(cac_cau)?)?;
        tt.vao.flush()?;
        let mut dong = String::new();
        if tt.ra.read_line(&mut dong)? == 0 {
            bail!("Tiến trình dịch offline đã tắt");
        }
        let v: serde_json::Value = serde_json::from_str(&dong)?;
        if let Some(loi) = v.get("loi") {
            bail!("Dịch offline lỗi: {loi}");
        }
        Ok(serde_json::from_value(v)?)
    })();
    if kq.is_err() {
        *khoa = None; // lần sau khởi động lại
    }
    kq
}

/// Nạp sẵn mô hình ở luồng nền (lúc bật dịch) để câu đầu tiên không phải chờ.
pub fn nap_san() {
    if !co_the_dung() {
        return;
    }
    if dung_nllb().is_some() {
        std::thread::spawn(|| {
            if let Ok(mut k) = TT_NLLB.lock() {
                if k.is_none() {
                    *k = khoi_dong_nllb().ok();
                }
            }
        });
        return;
    }
    std::thread::spawn(|| {
        if let Ok(mut k) = TT.lock() {
            if k.is_none() {
                *k = khoi_dong().ok();
            }
        }
    });
}

pub fn tat() {
    if let Ok(mut k) = TT_NLLB.lock() {
        if let Some(mut t) = k.take() {
            let _ = t._con.kill();
        }
    }
    if let Ok(mut k) = TT.lock() {
        if let Some(mut t) = k.take() {
            let _ = t._con.kill();
        }
    }
}
