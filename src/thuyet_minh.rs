//! Thuyết minh phim tiếng Việt: đọc từng dòng phụ đề đã dịch bằng một giọng chuẩn (VieNeu), có cảm xúc,
//! đặt đúng thời điểm, hạ tiếng gốc khi thuyết minh nói, trộn ra file phim mới (hoặc file âm thanh).
//! Cảm xúc làm bằng hai cách kết hợp:
//!   1. Nhấn nhá theo câu: đoán loại câu từ dấu câu / từ khóa → chỉnh to nhỏ, nhanh chậm, cao thấp.
//!   2. Giọng mẫu theo cảm xúc: mỗi giọng có bộ 3 mẫu (bình thường / gấp rút / buồn); câu nào dùng mẫu đó.

use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, bail, Result};
use serde_json::json;

use crate::duong_dan;
use crate::viet_hoa::cd_giong::lam_sach_loi;
use crate::viet_hoa::{giong_vieneu as gv, wwise};

/// 6 giọng thuyết minh (kể chuyện / đọc truyện) trong số 25 giọng dựng sẵn của VieNeu.
pub const GIONG: [(&str, &str); 6] = [
    ("Thiện Minh", "Nam • kể chuyện"),
    ("Thái Sơn", "Nam • kể chuyện"),
    ("Đức Trí", "Nam • đọc truyện"),
    ("Ngọc Linh", "Nữ • kể chuyện"),
    ("Mỹ Duyên", "Nữ • đọc truyện"),
    ("Thục Đoan", "Nữ • kể chuyện"),
];

#[derive(Clone)]
pub struct Tuy {
    pub giong: String,
    /// cách 2: giọng mẫu theo cảm xúc
    pub theo_cam_xuc: bool,
    /// cách 1: nhấn nhá theo câu
    pub nhan_nha: bool,
    /// độ mạnh nhấn nhá 0.3–1.0
    pub cuong_do: f64,
    /// chỉ làm N dòng đầu để nghe thử
    pub thu_dau: Option<usize>,
    /// giọng của bạn trong kho giọng (tên file .wav); None = giọng dựng sẵn `giong`
    pub tu_kho: Option<String>,
    /// nhiều giọng: người nói của từng dòng (cùng thứ tự `dong`; rỗng = giọng mặc định)
    pub nguoi: Vec<String>,
    /// người nói → giọng ("Thiện Minh" dựng sẵn hoặc "kho:<tên file>")
    pub giong_nguoi: std::collections::HashMap<String, String>,
    /// dời cả giọng thuyết minh (giây): âm = đọc sớm hơn, dương = muộn hơn
    pub lech: f64,
    /// tách giọng gốc khỏi nhạc nền (mô hình UVR MDX) rồi chỉ hạ giọng gốc khi thuyết minh nói;
    /// lỗi thì tự quay về cách trộn cũ
    pub tach_giong: bool,
    /// tăng / giảm âm lượng giọng thuyết minh (dB, 0 = như cũ; có chặn đỉnh chống vỡ tiếng)
    pub tang_db: f64,
    /// nhiều giọng: giả lập giọng gốc của từng người nói (VieNeu nhân bản từ câu thoại gốc);
    /// người nói không lấy được mẫu thì dùng giọng trong `giong_nguoi`
    pub giong_goc: bool,
}

/// Bảng "cách đọc tên riêng" của người dùng: mỗi dòng `Tên => cách viết để đọc` (vd `Jess => Giét`).
/// Tên không có trong bảng được đọc NGUYÊN VĂN – VieNeu đọc tên tiếng Anh tốt hơn các luật phiên âm tự động.
pub fn tep_ten_doc() -> PathBuf {
    duong_dan::file_du_lieu("doc_ten_rieng.txt")
}

pub fn doc_ten_doc() -> Vec<(String, String)> {
    std::fs::read_to_string(tep_ten_doc())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (a, b) = l.split_once("=>")?;
            let (a, b) = (a.trim(), b.trim());
            (!a.is_empty() && !b.is_empty()).then(|| (a.to_string(), b.to_string()))
        })
        .collect()
}

fn ap_ten(chu: &str, bang: &[(String, String)]) -> String {
    let mut ra = chu.to_string();
    for (a, b) in bang {
        if let Ok(re) = regex::Regex::new(&format!(
            r"(?i)(^|[^\p{{L}}]){}($|[^\p{{L}}])",
            regex::escape(a)
        )) {
            // thay lặp (hai tên sát nhau cùng dùng một ký tự ngăn)
            for _ in 0..2 {
                ra = re
                    .replace_all(&ra, |c: &regex::Captures| {
                        format!("{}{}{}", &c[1], b, &c[2])
                    })
                    .into_owned();
            }
        }
    }
    ra
}

/// Đoán cảm xúc từ câu tiếng Việt (ưu tiên: gấp rút > nhấn mạnh > buồn > hỏi > bình thường).
pub fn phan_loai(vi: &str) -> &'static str {
    let t = vi.to_lowercase();
    let co = |ds: &[&str]| ds.iter().any(|k| t.contains(k));
    let cham_than = t.matches('!').count();
    if (cham_than >= 1
        && co(&[
            "chạy",
            "mau",
            "nhanh lên",
            "cẩn thận",
            "nguy hiểm",
            "giết",
            "tránh",
            "cứu",
            "khẩn",
            "tấn công",
            "bắn",
            "nổ",
            "đừng",
        ]))
        || cham_than >= 2
    {
        "gap_rut"
    } else if cham_than == 1 {
        "nhan_manh"
    } else if t.contains("...")
        || t.contains('…')
        || co(&[
            "khóc",
            "nước mắt",
            "buồn",
            "đã chết",
            "cô đơn",
            "xin lỗi",
            "tạm biệt",
            "vĩnh biệt",
            "đau đớn",
            "tiếc",
            "mất rồi",
        ])
    {
        "buon"
    } else if t.trim_end().ends_with('?') {
        "hoi"
    } else {
        "binh_thuong"
    }
}

/// Bộ giọng cho một giọng trong kho: mẫu chính làm "bình thường"; có thêm file `<tên>_gap_rut.wav` /
/// `<tên>_buon.wav` cạnh nó thì dùng cho câu gấp rút / buồn, không thì dùng lại mẫu chính.
/// → (thư mục bộ giọng, chữ ký nội dung để đổi giọng thì đọc lại)
fn bo_tu_kho(file: &str) -> Result<(PathBuf, String)> {
    let kho = crate::viet_hoa::clone_giong::kho_giong();
    let goc = kho.join(file);
    if !goc.is_file() {
        bail!("không thấy giọng {file} trong kho giọng");
    }
    let stem = file.trim_end_matches(".wav");
    let thu = thu_muc_giong(&format!("kho_{stem}"));
    std::fs::create_dir_all(&thu)?;
    std::fs::copy(&goc, thu.join("binh_thuong.wav"))?;
    let mut sig = std::fs::metadata(&goc)
        .map(|m| m.len())
        .unwrap_or(0)
        .to_string();
    for k in ["gap_rut", "buon"] {
        let ung = [
            kho.join(format!("{stem}_{k}.wav")),
            kho.join(format!("{stem}__{k}.wav")),
        ];
        let nguon = ung.iter().find(|p| p.is_file()).unwrap_or(&goc);
        std::fs::copy(nguon, thu.join(format!("{k}.wav")))?;
        sig += &format!(
            "-{}",
            std::fs::metadata(nguon).map(|m| m.len()).unwrap_or(0)
        );
    }
    Ok((thu, sig))
}

/// Bộ giọng (3 mẫu cảm xúc giống nhau) từ giọng mẫu cắt trong phim. → (thư mục, chữ ký nội dung)
fn bo_tu_mau(p: &Path) -> Result<(PathBuf, String)> {
    let b = std::fs::read(p)?;
    let sig = format!("{:x}", md5::compute(&b))[..12].to_string();
    let thu = p.with_extension("").with_file_name(format!(
        "bo_{}",
        p.file_stem().unwrap_or_default().to_string_lossy()
    ));
    std::fs::create_dir_all(&thu)?;
    for k in ["binh_thuong", "gap_rut", "buon"] {
        std::fs::write(thu.join(format!("{k}.wav")), &b)?;
    }
    Ok((thu, sig))
}

/// Giọng mẫu của từng người nói, cắt từ giọng gốc đã tách (nếu bật tách giọng) hoặc từ phim.
/// → None nếu bị dừng.
fn mau_nhan_vat(
    phim: &Path,
    dong: &[(f64, f64, String)],
    tm: &Path,
    t: &Tuy,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
) -> Result<Option<crate::giong_nhan_vat::MauNhanVat>> {
    let mut nguon = phim.to_path_buf();
    if t.tach_giong {
        // tách trước để mẫu sạch nhạc nền; kết quả được giữ lại nên bước trộn không tách lại
        match tach_giong(phim, tm, dung, bao) {
            Ok(Some((g, _))) => nguon = g,
            Ok(None) => return Ok(None),
            Err(e) => duong_dan::nhat_ky(&format!("tách giọng (cho giọng giả lập): {e}")),
        }
    }
    let doan: Vec<(f64, f64)> = dong.iter().map(|d| (d.0, d.1)).collect();
    let mut nguoi = t.nguoi.clone();
    nguoi.resize(doan.len(), String::new());
    crate::giong_nhan_vat::tao_tat_ca(&nguon, tm, &doan, &nguoi, bao).map(Some)
}

pub fn thu_muc_bo() -> PathBuf {
    duong_dan::du_lieu().join("giong_thuyet_minh")
}

fn thu_muc_giong(g: &str) -> PathBuf {
    thu_muc_bo().join(g.replace(' ', "_"))
}

/// Bộ giọng cảm xúc của `g` đã đủ 3 mẫu chưa.
pub fn co_bo(g: &str) -> bool {
    ["binh_thuong", "gap_rut", "buon"]
        .iter()
        .all(|k| thu_muc_giong(g).join(format!("{k}.wav")).is_file())
}

/// Tạo bộ giọng cảm xúc (3 mẫu) cho các giọng dựng sẵn. → false nếu bị dừng.
pub fn tao_bo(giongs: &[&str], dung: &AtomicBool, bao: &dyn Fn(&str)) -> Result<bool> {
    let tam = duong_dan::du_lieu().join("tam").join("thuyet_minh");
    gv::chay_kich_ban(
        "thuyet_minh.py",
        &json!({"che_do": "tao_bo", "giong": giongs, "ra": thu_muc_bo().to_string_lossy()}),
        &tam,
        "Tạo bộ giọng cảm xúc",
        dung,
        bao,
    )
}

pub(crate) fn ffbin(t: &str) -> PathBuf {
    duong_dan::cong_cu().join("ffmpeg").join("bin").join(t)
}

pub(crate) fn an(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// (giây, có hình không)
fn thong_tin(p: &Path) -> Result<(f64, bool)> {
    let mut c = Command::new(ffbin("ffprobe.exe"));
    an(&mut c)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type",
            "-of",
            "json",
        ])
        .arg(p)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let o = c.output()?;
    let v: serde_json::Value = serde_json::from_slice(&o.stdout)?;
    let giay = v["format"]["duration"]
        .as_str()
        .and_then(|x| x.parse().ok())
        .ok_or_else(|| anyhow!("không đo được thời lượng phim"))?;
    let hinh = v["streams"]
        .as_array()
        .is_some_and(|a| a.iter().any(|s| s["codec_type"] == "video"));
    Ok((giay, hinh))
}

const SR: u32 = 48000;

/// File WAV mono 16 bit dài cố định, ghi chèn từng đoạn vào đúng vị trí (không giữ cả phim trong RAM).
struct WavDai {
    f: std::fs::File,
}

impl WavDai {
    fn tao(p: &Path, so_mau: u64) -> Result<Self> {
        let mut f = std::fs::File::create(p)?;
        let n = (so_mau * 2) as u32;
        f.write_all(b"RIFF")?;
        f.write_all(&(36 + n).to_le_bytes())?;
        f.write_all(b"WAVEfmt ")?;
        f.write_all(&16u32.to_le_bytes())?;
        f.write_all(&[1, 0, 1, 0])?;
        f.write_all(&SR.to_le_bytes())?;
        f.write_all(&(SR * 2).to_le_bytes())?;
        f.write_all(&[2, 0, 16, 0])?;
        f.write_all(b"data")?;
        f.write_all(&n.to_le_bytes())?;
        f.set_len(44 + n as u64)?;
        Ok(Self { f })
    }

    fn ghi_tai(&mut self, vt: u64, x: &[f32]) -> Result<()> {
        self.f.seek(SeekFrom::Start(44 + vt * 2))?;
        let mut b = Vec::with_capacity(x.len() * 2);
        for v in x {
            b.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        self.f.write_all(&b)?;
        Ok(())
    }
}

pub struct KetQua {
    pub phim_moi: PathBuf,
    pub giong: PathBuf,
    pub so_dong: usize,
    pub tong_dong: usize,
    pub bo_qua: usize,
    /// dòng bị rút ngắn vì đọc quá dài so với khoảng trống đến câu sau
    pub so_cat: usize,
    pub bao_cao: PathBuf,
    /// ghi chú thêm (vd tách giọng lỗi nên dùng cách trộn cũ)
    pub ghi_chu: String,
}

/// nén nhịp tối đa khi câu Việt dài hơn khung thoại gốc
const TOI_DA_NEN: f64 = 1.75;

/// Khung thời gian cho một câu: đúng nhịp thoại gốc (+0,3 s), không lấn sang câu sau.
fn khung_doc(a: f64, b: f64, bat_dau_sau: Option<f64>) -> f64 {
    let gioi_han_sau = bat_dau_sau.map(|n| n - a - 0.05).unwrap_or(8.0);
    ((b - a) + 0.3).min(gioi_han_sau).clamp(0.6, 12.0)
}

/// Thời điểm bắt đầu đọc: đúng lúc thoại (+ lệch người dùng chọn); câu trước còn đọc thì chờ,
/// nhưng không trễ quá `MAX_TRE` (quá thì cắt đuôi câu trước) để giọng không trôi chậm dần.
const MAX_TRE: f64 = 0.5;
fn luc_doc(a: f64, lech: f64, het_truoc: f64) -> f64 {
    let goc = (a + lech).max(0.0);
    goc.max(het_truoc + 0.05).min(goc + MAX_TRE)
}

/// Bỏ khoảng lặng ở đầu đoạn giọng (giữ 30 ms) để câu bật lên đúng lúc.
fn bo_lang_dau(x: Vec<f32>) -> Vec<f32> {
    let dau = x.iter().position(|v| v.abs() > 0.02).unwrap_or(0);
    let giu = (SR as usize * 3 / 100).min(dau);
    if dau > giu {
        x[dau - giu..].to_vec()
    } else {
        x
    }
}

fn id_dong(g: &str, cx: &str, chu: &str, t: &Tuy, khung: f64) -> String {
    let k = format!(
        "{g}|{cx}|{chu}|{}|{}|{:.2}|{khung:.1}|{TOI_DA_NEN}",
        t.theo_cam_xuc, t.nhan_nha, t.cuong_do
    );
    format!("{:x}", md5::compute(k.as_bytes()))[..12].to_string()
}

/// Thuyết minh cho `phim` theo các dòng (bắt đầu, kết thúc, câu tiếng Việt; rỗng = bỏ qua).
/// `tm`: thư mục làm việc của phim. → None nếu bị dừng.
pub fn thuyet_minh(
    phim: &Path,
    dong: &[(f64, f64, String)],
    tm: &Path,
    t: &Tuy,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
    tien: &dyn Fn(usize, usize),
) -> Result<Option<KetQua>> {
    if gv::tim_vieneu().is_none() {
        bail!("không tìm thấy VieNeu (bản GPU) – mở VieNeu, cài 'GPU' hoặc chạy Cài đặt > Tải công cụ");
    }
    if !ffbin("ffmpeg.exe").is_file() {
        bail!("thiếu ffmpeg trong cong_cu");
    }
    // 1. lọc dòng có tiếng Việt, tính khung thời gian mỗi dòng (đến lúc dòng sau bắt đầu)
    let mut loc: Vec<usize> = (0..dong.len())
        .filter(|&i| !lam_sach_loi(&dong[i].2).is_empty())
        .collect();
    let mut dl: Vec<(f64, f64, String)> = loc.iter().map(|&i| dong[i].clone()).collect();
    let bo_qua = dong.len() - dl.len();
    if dl.is_empty() {
        bail!("chưa có dòng phụ đề tiếng Việt nào – tạo phụ đề trước");
    }
    if let Some(n) = t.thu_dau {
        dl.truncate(n);
        loc.truncate(n);
    }
    // 2-3. giọng của từng dòng (một giọng cho cả phim, hoặc mỗi người nói một giọng) → VieNeu đọc từng nhóm giọng
    let ten_doc = doc_ten_doc();
    let mac_dinh = match &t.tu_kho {
        Some(f) => format!("kho:{f}"),
        None => t.giong.clone(),
    };
    let mut ghi_chu = String::new();
    let mau_nv = if t.giong_goc && t.nguoi.iter().any(|l| !l.is_empty()) {
        match mau_nhan_vat(phim, dong, tm, t, dung, bao) {
            Ok(Some(m)) => {
                if !m.ghi_chu.is_empty() {
                    ghi_chu = format!("Giọng giả lập: {}.", m.ghi_chu.join("; "));
                }
                m.mau
            }
            Ok(None) => return Ok(None),
            Err(e) => {
                duong_dan::nhat_ky(&format!("giọng giả lập: {e}"));
                ghi_chu = format!(
                    "Không lấy được giọng gốc nhân vật ({e}) nên dùng giọng đã chọn cho từng người."
                );
                Default::default()
            }
        }
    } else {
        Default::default()
    };
    let giong_dong: Vec<String> = loc
        .iter()
        .map(|&i| {
            let l = t.nguoi.get(i).filter(|l| !l.is_empty());
            if let Some(l) = l.filter(|l| mau_nv.contains_key(*l)) {
                return format!("goc:{l}");
            }
            l.and_then(|l| t.giong_nguoi.get(l))
                .cloned()
                .unwrap_or_else(|| mac_dinh.clone())
        })
        .collect();
    let wav_dir = tm.join("thuyet_minh").join("wav");
    std::fs::create_dir_all(&wav_dir)?;
    let mut ids = vec![String::new(); dl.len()];
    let mut nhom: std::collections::BTreeMap<String, Vec<usize>> = Default::default();
    for (i, g) in giong_dong.iter().enumerate() {
        nhom.entry(g.clone()).or_default().push(i);
    }
    let n = dl.len();
    let mut da_doc = 0usize;
    for (g, chi_so) in &nhom {
        let goc = g
            .strip_prefix("goc:")
            .and_then(|l| Some((l, mau_nv.get(l)?)));
        let (tu_kho, preset) = match g.strip_prefix("kho:") {
            Some(f) => (Some(f.to_string()), t.giong.clone()),
            None if goc.is_some() => (None, t.giong.clone()),
            None => (None, g.clone()),
        };
        let (bo_dir, giong_id) = if let Some((l, p)) = goc {
            let (d, sig) = bo_tu_mau(p)?;
            (Some(d), format!("goc:{l}#{sig}"))
        } else if let Some(f) = &tu_kho {
            let (d, sig) = bo_tu_kho(f)?;
            (Some(d), format!("kho:{f}#{sig}"))
        } else {
            if t.theo_cam_xuc && !co_bo(&preset) {
                bao(&format!(
                    "Tạo bộ giọng cảm xúc cho {preset} (lần đầu, ~1 phút)..."
                ));
                if !tao_bo(&[&preset], dung, bao)? {
                    return Ok(None);
                }
            }
            (
                t.theo_cam_xuc.then(|| thu_muc_giong(&preset)),
                preset.clone(),
            )
        };
        let mut ds = Vec::new();
        for &i in chi_so {
            let (a, b, vi) = &dl[i];
            let cx = phan_loai(vi);
            let chu = ap_ten(&lam_sach_loi(vi), &ten_doc);
            // khung = nhịp thoại gốc, không vượt quá lúc dòng sau bắt đầu (câu dài thì nén nhịp)
            let khung = khung_doc(*a, *b, dl.get(i + 1).map(|n| n.0));
            let id = id_dong(&giong_id, cx, &chu, t, khung);
            ds.push(json!({"id": id, "text": chu, "giay": khung, "cam_xuc": cx}));
            ids[i] = id;
        }
        let viec = json!({
            "che_do": "doc", "giong": preset, "ra": wav_dir.to_string_lossy(), "ds": ds,
            "bo": bo_dir.map(|d| d.to_string_lossy().into_owned()),
            "nhan_nha": t.nhan_nha, "cuong_do": t.cuong_do, "toi_da": TOI_DA_NEN,
            // mẫu cắt từ phim còn lẫn nhạc / tiếng động: để VieNeu khử ồn mẫu
            "khu_on": goc.is_some() && !t.tach_giong,
        });
        let ten_hien = match (&tu_kho, goc) {
            (Some(f), _) => format!("{f} (giọng của bạn)"),
            (None, Some((l, _))) => format!("giả lập giọng gốc của {l}"),
            _ => preset.clone(),
        };
        bao(&format!(
            "VieNeu đang đọc {} dòng bằng giọng {ten_hien}...",
            chi_so.len()
        ));
        let truoc_xong = da_doc;
        if !gv::chay_kich_ban(
            "thuyet_minh.py",
            &viec,
            &tm.join("thuyet_minh"),
            "Thuyết minh: VieNeu đã đọc",
            dung,
            &|s| {
                bao(s);
                if let Some((a, _)) = s.rsplit_once(' ').and_then(|x| x.1.split_once('/')) {
                    tien(truoc_xong + a.parse::<usize>().unwrap_or(0), n);
                }
            },
        )? {
            return Ok(None);
        }
        da_doc += chi_so.len();
    }
    // 4. xếp các đoạn vào đúng thời điểm
    bao("Đang xếp giọng thuyết minh vào đúng thời điểm...");
    let (dai, co_hinh) = thong_tin(phim)?;
    let cuoi = dl.last().map(|d| d.0).unwrap_or(0.0) + 15.0;
    let tong = (dai.max(cuoi) * SR as f64) as u64;
    let giong_wav = tm.join("thuyet_minh").join("giong.wav");
    let mut w = WavDai::tao(&giong_wav, tong)?;
    // mỗi dòng bắt đầu đúng lúc thoại (a); nếu dòng trước còn đang đọc thì lùi lại tối đa MAX_TRE giây.
    // Chỉ khi lùi quá MAX_TRE mới rút ngắn dòng trước.
    let (mut da, mut so_cat) = (0usize, 0usize);
    let mut bc: Vec<(f64, String)> = Vec::new();
    for (a, _, vi) in dong.iter().filter(|d| lam_sach_loi(&d.2).is_empty()) {
        bc.push((
            *a,
            format!("{a:7.1}s  BỎ QUA  (chưa có bản dịch tiếng Việt)  {vi}"),
        ));
    }
    if let Some(n) = t.thu_dau {
        for (a, _, vi) in dong
            .iter()
            .filter(|d| !lam_sach_loi(&d.2).is_empty())
            .skip(n)
        {
            bc.push((
                *a,
                format!("{a:7.1}s  CHƯA LÀM  (chế độ thử {n} dòng đầu)  {vi}"),
            ));
        }
    }
    let mut truoc: Option<(u64, Vec<f32>, usize)> = None; // (vị trí mẫu, dữ liệu, chỉ số trong bc)
    let mut het_truoc = 0.0f64;
    for (i, (a, _, vi)) in dl.iter().enumerate() {
        let p = wav_dir.join(format!("{}.wav", ids[i]));
        let doc = std::fs::read(&p).ok().and_then(|b| wwise::doc_wav(&b).ok());
        let Some((x, ts)) = doc else {
            bc.push((
                *a,
                format!("{a:7.1}s  BỎ QUA  (VieNeu không tạo được giọng)  {vi}"),
            ));
            continue;
        };
        let x = bo_lang_dau(if ts == SR {
            x
        } else {
            wwise::chuan_hoa(&x, ts, 0.0)
        });
        let bd = luc_doc(*a, t.lech, het_truoc);
        if let Some((vt, mut xs, idx)) = truoc.take() {
            let toi_da = ((bd * SR as f64) as i64 - vt as i64).max(0) as usize;
            if xs.len() > toi_da && toi_da > 1500 {
                xs.truncate(toi_da);
                let m = 1440.min(xs.len());
                let l = xs.len();
                for k in 0..m {
                    xs[l - m + k] *= 1.0 - k as f32 / m as f32;
                }
                so_cat += 1;
                bc[idx].1.push_str("  [bị cắt cuối câu]");
            }
            w.ghi_tai(vt, &xs)?;
        }
        het_truoc = bd + x.len() as f64 / SR as f64;
        bc.push((
            *a,
            format!(
                "{a:7.1}s  đọc lúc {bd:.1}s (+{:.1}s)  [{}]  {vi}",
                bd - a,
                phan_loai(vi)
            ),
        ));
        truoc = Some(((bd * SR as f64) as u64, x, bc.len() - 1));
        da += 1;
        if dung.load(Ordering::Relaxed) {
            return Ok(None);
        }
    }
    if let Some((vt, xs, _)) = truoc.take() {
        w.ghi_tai(vt, &xs)?;
    }
    bc.sort_by(|x, y| x.0.total_cmp(&y.0));
    let bao_cao = tm.join("thuyet_minh").join("bao_cao.txt");
    let _ = std::fs::write(
        &bao_cao,
        bc.iter()
            .map(|x| x.1.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    );
    drop(w);
    // 5. trộn: hạ tiếng gốc khi thuyết minh nói (sidechain), giữ hình
    let ten = phim
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let thu_ra = phim
        .parent()
        .filter(|p| {
            std::fs::metadata(p)
                .map(|m| !m.permissions().readonly())
                .unwrap_or(false)
        })
        .unwrap_or(tm);
    let phim_moi = thu_ra.join(format!(
        "{ten}_thuyetminh.{}",
        if co_hinh { "mp4" } else { "m4a" }
    ));
    let giong_m4a = thu_ra.join(format!("{ten}_thuyetminh_giong.m4a"));
    let tach = if t.tach_giong {
        match tach_giong(phim, tm, dung, bao) {
            Ok(Some(x)) => Some(x),
            Ok(None) => return Ok(None),
            Err(e) => {
                ghi_chu += &format!(
                    " Tách giọng gốc không được ({e}) nên đã dùng cách trộn cũ (hạ cả tiếng gốc)."
                );
                duong_dan::nhat_ky(&format!("tách giọng: {e}"));
                None
            }
        }
    } else {
        None
    };
    bao("Đang trộn giọng thuyết minh vào phim (ffmpeg)...");
    let mut ket = tron(
        phim,
        &giong_wav,
        tach.as_ref(),
        co_hinh,
        &phim_moi,
        t.tang_db,
        dung,
    );
    if let (Some(_), Err(e)) = (&tach, &ket) {
        ghi_chu += &format!(" Trộn kiểu tách giọng lỗi ({e}) nên đã dùng cách trộn cũ.");
        duong_dan::nhat_ky(&format!("trộn tách giọng: {e}"));
        ket = tron(phim, &giong_wav, None, co_hinh, &phim_moi, t.tang_db, dung);
    }
    if !ket? {
        return Ok(None);
    }
    // file giọng riêng (nhỏ) để dùng với trình phát khác / làm tư liệu
    let mut c2 = Command::new(ffbin("ffmpeg.exe"));
    an(&mut c2)
        .args(["-y", "-v", "error", "-i"])
        .arg(&giong_wav)
        .args(
            crate::am_luong::loc_ffmpeg(t.tang_db)
                .map(|f| ["-af".to_string(), f])
                .into_iter()
                .flatten(),
        )
        .args(["-t", &format!("{dai:.2}"), "-c:a", "aac", "-b:a", "96k"])
        .arg(&giong_m4a)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = c2.status();
    let _ = std::fs::remove_file(&giong_wav);
    Ok(Some(KetQua {
        phim_moi,
        giong: giong_m4a,
        so_dong: da,
        tong_dong: dong.len(),
        bo_qua,
        so_cat,
        bao_cao,
        ghi_chu: ghi_chu.trim().to_string(),
    }))
}

/// Trộn giọng thuyết minh vào phim bằng ffmpeg. `tach` = (giọng gốc, nhạc nền) nếu đã tách.
/// → false nếu bị dừng.
fn tron(
    phim: &Path,
    giong_wav: &Path,
    tach: Option<&(PathBuf, PathBuf)>,
    co_hinh: bool,
    phim_moi: &Path,
    tang_db: f64,
    dung: &AtomicBool,
) -> Result<bool> {
    let mut c = Command::new(ffbin("ffmpeg.exe"));
    an(&mut c)
        .args(["-y", "-v", "error", "-i"])
        .arg(phim)
        .arg("-i")
        .arg(giong_wav);
    if let Some((g, n)) = tach {
        c.arg("-i").arg(g).arg("-i").arg(n);
    }
    // có tách: chỉ giọng gốc bị hạ mạnh khi thuyết minh nói; nhạc nền / tiếng động giữ nguyên
    c.args(["-filter_complex", &loc_tron(tach.is_some(), tang_db)]);
    if co_hinh {
        c.args(["-map", "0:v", "-c:v", "copy"]);
    }
    c.args(["-map", "[m]", "-c:a", "aac", "-b:a", "192k"])
        .arg(phim_moi)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut con = c.spawn()?;
    loop {
        if dung.load(Ordering::Relaxed) {
            let _ = con.kill();
            let _ = con.wait();
            return Ok(false);
        }
        if let Some(st) = con.try_wait()? {
            if !st.success() {
                let mut e = String::new();
                if let Some(mut s) = con.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut s, &mut e);
                }
                bail!("ffmpeg trộn lỗi: {}", e.lines().last().unwrap_or(""));
            }
            return Ok(true);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// Cách trộn cũ: hạ cả tiếng gốc khi thuyết minh nói.
const LOC_CU: &str = "[1:a]asplit=2[sc][n];[0:a][sc]sidechaincompress=threshold=0.02:ratio=9:attack=15:release=450[bg];[bg][n]amix=inputs=2:duration=first:normalize=0[m]";
/// Có tách giọng (đầu vào 2 = giọng gốc, 3 = nhạc nền): chỉ hạ giọng gốc, giữ nhạc nền.
const LOC_TACH: &str = "[1:a]asplit=2[sc][n];[2:a][sc]sidechaincompress=threshold=0.01:ratio=20:attack=10:release=350[v];[3:a][v][n]amix=inputs=3:duration=first:normalize=0[m]";

/// Bộ lọc trộn. `tang_db` ≠ 0: chỉ nhánh giọng thuyết minh được tăng / giảm (nhánh điều khiển hạ tiếng gốc
/// giữ nguyên nên mức hạ không đổi), rồi chặn đỉnh cả bản trộn để không vỡ tiếng.
fn loc_tron(tach: bool, tang_db: f64) -> String {
    let goc = if tach { LOC_TACH } else { LOC_CU };
    if tang_db == 0.0 {
        return goc.to_string();
    }
    goc.replacen(
        "[1:a]asplit=2[sc][n];",
        &format!("[1:a]asplit=2[sc][n0];[n0]volume={tang_db:.1}dB[n];"),
        1,
    )
    .replacen("[m]", "[m0];[m0]alimiter=limit=0.95:level=0[m]", 1)
}

/// Tách tiếng phim thành (giọng gốc, nhạc nền) bằng `scripts\tach_giong.py` (mô hình UVR-MDX-NET-Voc_FT,
/// cách chạy theo python-audio-separator, MIT). Kết quả lưu trong `tm\tach_giong`, làm lại chỉ khi đổi phim.
/// → None nếu bị dừng.
fn tach_giong(
    phim: &Path,
    tm: &Path,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
) -> Result<Option<(PathBuf, PathBuf)>> {
    let py = duong_dan::python()
        .ok_or_else(|| anyhow!("chưa có Python riêng (Cài đặt > Tải công cụ)"))?;
    let kb = duong_dan::goc().join("scripts").join("tach_giong.py");
    if !kb.is_file() {
        bail!("thiếu {}", kb.display());
    }
    let thu = tm.join("tach_giong");
    std::fs::create_dir_all(&thu)?;
    let (g, n) = (thu.join("giong_goc.wav"), thu.join("nhac_nen.wav"));
    let md = std::fs::metadata(phim)?;
    let dau = format!(
        "{}|{}|{:?}",
        phim.display(),
        md.len(),
        md.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
    );
    let danh_dau = thu.join("nguon.txt");
    if g.is_file() && n.is_file() && std::fs::read_to_string(&danh_dau).is_ok_and(|s| s == dau) {
        return Ok(Some((g, n)));
    }
    let _ = std::fs::remove_file(&danh_dau);
    bao("Tách giọng gốc: đang lấy tiếng phim...");
    let vao = thu.join("vao.wav");
    let o = an(Command::new(ffbin("ffmpeg.exe"))
        .args(["-y", "-v", "error", "-i"])
        .arg(phim)
        .args([
            "-vn",
            "-map",
            "0:a:0",
            "-ac",
            "2",
            "-ar",
            "44100",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&vao))
    .stdin(Stdio::null())
    .output()?;
    if !o.status.success() || !vao.is_file() {
        bail!("không lấy được tiếng phim");
    }
    let viec = thu.join("viec.json");
    std::fs::write(
        &viec,
        serde_json::to_vec(&json!({
            "vao": vao.to_string_lossy(),
            "giong": g.to_string_lossy(),
            "nen": n.to_string_lossy(),
            "mo_hinh": duong_dan::cong_cu().join("mo_hinh_tach_giong").to_string_lossy(),
        }))?,
    )?;
    let kq = (|| -> Result<Option<()>> {
        let mut da_cai = false;
        loop {
            let ma = chay_tach(&py, &kb, &viec, &thu, dung, bao)?;
            match ma {
                None => return Ok(None),
                Some(0) => return Ok(Some(())),
                Some(5) if !da_cai => {
                    da_cai = true;
                    bao("Lần đầu: đang cài onnxruntime để tách giọng (giữ nguyên các thư viện đang có)...");
                    cai_onnxruntime(&py, &thu)?;
                }
                Some(m) => {
                    let nk = std::fs::read_to_string(thu.join("nhat_ky.txt")).unwrap_or_default();
                    let cuoi: Vec<&str> = nk.lines().rev().take(2).collect();
                    bail!("tách giọng lỗi (mã {m}): {}", cuoi.join(" | "));
                }
            }
        }
    })();
    let _ = std::fs::remove_file(&vao);
    match kq? {
        None => Ok(None),
        Some(()) => {
            std::fs::write(&danh_dau, dau)?;
            Ok(Some((g, n)))
        }
    }
}

/// Chạy script tách, báo tiến độ, dừng được. → mã thoát (None = bị dừng).
fn chay_tach(
    py: &Path,
    kb: &Path,
    viec: &Path,
    thu: &Path,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
) -> Result<Option<i32>> {
    use std::io::BufRead;
    let nk = std::fs::File::create(thu.join("nhat_ky.txt"))?;
    let mut c = Command::new(py);
    an(c.arg("-I")
        .arg(kb)
        .arg(viec)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .current_dir(thu))
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::from(nk));
    let mut con = c.spawn()?;
    let cuoi = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let doc = {
        let cuoi = cuoi.clone();
        let ra = con.stdout.take();
        std::thread::spawn(move || {
            let Some(ra) = ra else { return };
            for d in std::io::BufReader::new(ra).lines().map_while(Result::ok) {
                *cuoi.lock().unwrap_or_else(|e| e.into_inner()) = d;
            }
        })
    };
    let mut may = "";
    loop {
        if dung.load(Ordering::Relaxed) {
            let _ = con.kill();
            let _ = con.wait();
            return Ok(None);
        }
        let d = cuoi.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut t = d.split_whitespace();
        match t.next() {
            Some("GPU") => may = " (card đồ họa)",
            Some("CPU") => may = " (CPU – chậm, khoảng bằng độ dài phim)",
            Some("TAI") => bao("Tách giọng gốc: đang tải mô hình (~65 MB, một lần)..."),
            Some("TIEN") => {
                if let (Some(a), Some(b)) = (
                    t.next().and_then(|x| x.parse::<f64>().ok()),
                    t.next().and_then(|x| x.parse::<f64>().ok()),
                ) {
                    bao(&format!(
                        "Tách giọng gốc khỏi nhạc nền{may}: {:.0}%",
                        100.0 * a / b.max(1.0)
                    ));
                }
            }
            _ => {}
        }
        if let Some(st) = con.try_wait()? {
            let _ = doc.join();
            return Ok(Some(st.code().unwrap_or(-1)));
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
}

/// Cài onnxruntime vào Python riêng mà KHÔNG đổi phiên bản thư viện nào đang có (ràng buộc theo pip freeze):
/// thử bản GPU trước, không được thì bản CPU. Bản GPU mà thiếu CUDA thì onnxruntime tự chạy bằng CPU.
fn cai_onnxruntime(py: &Path, thu: &Path) -> Result<()> {
    let o = an(Command::new(py)
        .args(["-m", "pip", "freeze", "--disable-pip-version-check"])
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME"))
    .stdin(Stdio::null())
    .output()?;
    let rang_buoc: String = String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter(|d| d.contains("==") && !d.starts_with('-'))
        .map(|d| format!("{d}\n"))
        .collect();
    let rb = thu.join("rang_buoc.txt");
    std::fs::write(&rb, rang_buoc)?;
    // 1.26.0 = bản cuối dùng CUDA 12 + cuDNN 9 (khớp torch cu128 của VieNeu); từ 1.27 cần CUDA 13
    for goi in ["onnxruntime-gpu==1.26.0", "onnxruntime"] {
        let ok = an(Command::new(py)
            .args([
                "-m",
                "pip",
                "install",
                "--no-warn-script-location",
                "--disable-pip-version-check",
                "-c",
            ])
            .arg(&rb)
            .arg(goi)
            .env_remove("PYTHONPATH")
            .env_remove("PYTHONHOME"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
        if ok {
            return Ok(());
        }
    }
    bail!("không cài được onnxruntime")
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn loc_tron_tang_giong() {
        assert_eq!(loc_tron(false, 0.0), LOC_CU);
        let l = loc_tron(true, 6.0);
        assert!(l.starts_with("[1:a]asplit=2[sc][n0];[n0]volume=6.0dB[n];"));
        assert!(l.ends_with("[m0];[m0]alimiter=limit=0.95:level=0[m]"));
        assert_eq!(l.matches("[m]").count(), 1);
        // chạy thật bằng ffmpeg nếu máy có (Linux CI / sandbox)
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok()
        {
            for tach in [false, true] {
                let mut c = std::process::Command::new("ffmpeg");
                c.args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=f=220:d=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=f=440:d=1",
                ]);
                if tach {
                    c.args([
                        "-f",
                        "lavfi",
                        "-i",
                        "sine=f=330:d=1",
                        "-f",
                        "lavfi",
                        "-i",
                        "anoisesrc=d=1:a=0.1",
                    ]);
                }
                let o = c
                    .args([
                        "-filter_complex",
                        &loc_tron(tach, 12.0),
                        "-map",
                        "[m]",
                        "-f",
                        "null",
                        "-",
                    ])
                    .output()
                    .unwrap();
                assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            }
        }
    }

    #[test]
    fn phan_loai_dung() {
        assert_eq!(phan_loai("Chạy mau! Chúng đang đuổi theo!"), "gap_rut");
        assert_eq!(phan_loai("Được rồi!"), "nhan_manh");
        assert_eq!(phan_loai("Anh ấy lặng lẽ cúi đầu..."), "buon");
        assert_eq!(phan_loai("Bạn đi đâu vậy?"), "hoi");
        assert_eq!(phan_loai("Thành phố này rất yên bình."), "binh_thuong");
        assert_eq!(phan_loai("Không! Không! Đừng!"), "gap_rut");
    }

    #[test]
    fn ten_rieng_nguyen_van_hoac_theo_bang() {
        let b = vec![("Jess".to_string(), "Giét".to_string())];
        assert_eq!(
            ap_ten("Đưa Jess và Lara ra ngoài", &b),
            "Đưa Giét và Lara ra ngoài"
        );
        assert_eq!(ap_ten("Jess, Jess!", &b), "Giét, Giét!");
        assert_eq!(ap_ten("Jessica ở đây", &b), "Jessica ở đây");
        assert_eq!(ap_ten("Lara Croft", &[]), "Lara Croft");
    }

    #[test]
    fn id_theo_noi_dung() {
        let t = Tuy {
            giong: "Thiện Minh".into(),
            theo_cam_xuc: true,
            nhan_nha: true,
            cuong_do: 0.7,
            thu_dau: None,
            tu_kho: None,
            nguoi: Vec::new(),
            giong_nguoi: Default::default(),
            lech: 0.0,
            tach_giong: false,
            giong_goc: false,
            tang_db: 0.0,
        };
        assert_ne!(
            id_dong("a", "buon", "x", &t, 1.0),
            id_dong("a", "gap_rut", "x", &t, 1.0)
        );
        assert_ne!(
            id_dong("a", "buon", "x", &t, 1.0),
            id_dong("a", "buon", "x", &t, 2.0)
        );
        assert_eq!(id_dong("a", "buon", "x", &t, 1.0).len(), 12);
    }

    #[test]
    fn nhip_khop_thoai() {
        // câu sau sát nút: khung không lấn sang
        assert!((khung_doc(10.0, 12.0, Some(12.5)) - 2.3).abs() < 1e-9);
        assert!((khung_doc(10.0, 12.0, Some(12.1)) - 2.05).abs() < 1e-9);
        // đọc đúng lúc thoại, câu trước còn dài thì trễ tối đa 0,5 s – không trôi vài giây
        assert_eq!(luc_doc(10.0, 0.0, 0.0), 10.0);
        assert!((luc_doc(10.0, 0.0, 10.2) - 10.25).abs() < 1e-9);
        assert_eq!(luc_doc(10.0, 0.0, 14.0), 10.5);
        assert_eq!(luc_doc(10.0, -0.3, 0.0), 9.7);
        let mut x = vec![0.0f32; 4800];
        x.push(0.5);
        assert_eq!(bo_lang_dau(x).len(), 1441);
    }

    struct Bc;
    impl crate::viet_hoa::viec_dich::BaoCao for Bc {
        fn bao(&self, s: &str) {
            println!("{s}");
        }
        fn tien_do(&self, _: usize, _: usize, _: f64) {}
    }

    /// Cả chuỗi trên đoạn phim thật: FILE=<video> cargo test --release -- --ignored thuyet_minh_that --nocapture
    #[test]
    #[ignore]
    fn thuyet_minh_that() {
        use crate::phu_de_phim::ViecPhim;
        let f = std::env::var("FILE").unwrap();
        let dung = AtomicBool::new(false);
        let mut v = ViecPhim::moi(&f).unwrap();
        v.tai_va_nghe(None, &dung, &|s| println!("{s}"), &|_, _, _| {})
            .unwrap();
        let ds = v.cau_can_dich();
        v.viec.chay_offline(ds, &Bc).unwrap();
        let dong: Vec<(f64, f64, String)> = v
            .dong
            .iter()
            .map(|(a, b, c)| (*a, *b, v.viec.tim(c).unwrap_or_default()))
            .collect();
        for d in &dong {
            println!("{:.1} [{}] {}", d.0, phan_loai(&d.2), d.2);
        }
        let t = Tuy {
            giong: "Thiện Minh".into(),
            theo_cam_xuc: true,
            nhan_nha: true,
            cuong_do: 0.7,
            thu_dau: None,
            tu_kho: std::env::var("KHO").ok(),
            nguoi: Vec::new(),
            giong_nguoi: Default::default(),
            lech: 0.0,
            tach_giong: false,
            giong_goc: false,
            tang_db: 0.0,
        };
        let kq = thuyet_minh(
            v.phim.as_ref().map(|p| p.duong_dan.as_path()).unwrap(),
            &dong,
            &v.thu_muc_phim(),
            &t,
            &dung,
            &|s| println!("{s}"),
            &|a, b| println!("{a}/{b}"),
        )
        .unwrap()
        .unwrap();
        println!("{} dòng • {:?} • {:?}", kq.so_dong, kq.phim_moi, kq.giong);
        assert!(std::fs::metadata(&kq.phim_moi).unwrap().len() > 10_000);
    }
}
