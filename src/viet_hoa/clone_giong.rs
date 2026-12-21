//! Clone giọng: file ghi âm → giọng mẫu sạch (cắt theo giây, mono 48 kHz, lọc 70 Hz, bỏ lặng,
//! chuẩn hóa độ to) → nghe thử bằng VieNeu → lưu vào kho giọng (`<ổ>:\DichGame_LongTieng\giong_rieng`,
//! dùng chung với app cũ) → gán cho người nói từng game (`phan_bo.json`: "A", "B" = Crimson Desert,
//! "TR2013" = Tomb Raider 2013).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;

use anyhow::{anyhow, bail, Result};

use super::{giong_vieneu as gv, wwise};
use crate::duong_dan;

pub const TAN_SO: u32 = 48000;
/// VieNeu v3 Turbo chỉ dùng tối đa 8 giây giọng mẫu, phần sau bị bỏ.
pub const GIAY_TOI_DA: f64 = 8.0;
/// Chỉ xử lý tối đa chừng này giây đầu của đoạn (đủ dư để lấy 8 giây tiếng nói).
const GIAY_XU_LY: f64 = 120.0;
const RMS_DICH: f64 = 0.08;

/// API dùng bởi luồng clone khi cần quét toàn bộ nguồn để tìm mẫu tốt nhất.
/// Giữ mẫu ở 48 kHz cho các API VieNeu và kho giọng hiện có.
pub(crate) mod mau_tu_dong;

/// Thư mục kho giọng: thư mục `giong_rieng` đã có trên các ổ, nếu chưa có thì tạo cạnh dữ liệu app.
pub fn kho_giong() -> PathBuf {
    for o in "GFEDCHIJK".chars() {
        let p = PathBuf::from(format!(r"{o}:\DichGame_LongTieng\giong_rieng"));
        if p.is_dir() {
            return p;
        }
    }
    let g = duong_dan::du_lieu().join("giong_rieng");
    let _ = std::fs::create_dir_all(&g);
    g
}

/// Các file .wav trong kho (không tính bản cũ *_cu.wav), A–Z.
pub fn liet_ke() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(kho_giong())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            let l = n.to_lowercase();
            l.ends_with(".wav") && !l.ends_with("_cu.wav")
        })
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Giọng "chính" trong kho: bỏ `<tên>_gap_rut.wav` / `<tên>_buon.wav` khi đã có `<tên>.wav`
/// (đó là mẫu cảm xúc đi kèm, không phải giọng riêng).
pub fn liet_ke_chinh() -> Vec<String> {
    let ds = liet_ke();
    ds.iter()
        .filter(|f| {
            ["_gap_rut.wav", "_buon.wav"]
                .iter()
                .find_map(|h| f.strip_suffix(h))
                .map_or(true, |goc| !ds.iter().any(|x| x == &format!("{goc}.wav")))
        })
        .cloned()
        .collect()
}

/// Giọng này có kèm mẫu cảm xúc (gấp rút / buồn) không.
pub fn co_cam_xuc(file: &str) -> bool {
    let k = kho_giong();
    let stem = file.trim_end_matches(".wav");
    k.join(format!("{stem}_gap_rut.wav")).is_file() || k.join(format!("{stem}_buon.wav")).is_file()
}

/// Đọc file ghi âm: WAV đọc thẳng, định dạng khác (mp3, m4a, mp4, ogg...) qua ffmpeg.
pub fn doc_nguon(p: &Path) -> Result<(Vec<f32>, u32)> {
    if let Ok(b) = std::fs::read(p) {
        if let Ok(r) = wwise::doc_wav(&b) {
            return Ok(r);
        }
    }
    let ff = duong_dan::cong_cu()
        .join("ffmpeg")
        .join("bin")
        .join("ffmpeg.exe");
    if !ff.is_file() {
        bail!(
            "không đọc được file (không phải WAV) và thiếu {}",
            ff.display()
        );
    }
    let tam = duong_dan::du_lieu().join("tam");
    std::fs::create_dir_all(&tam)?;
    let ra = tam.join("clone_nguon.wav");
    let _ = std::fs::remove_file(&ra);
    let mut l = Command::new(ff);
    l.args(["-y", "-v", "error", "-i"])
        .arg(p)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-c:a", "pcm_s16le"])
        .arg(&ra)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        l.creation_flags(0x0800_0000);
    }
    if !l.status().is_ok_and(|s| s.success()) || !ra.is_file() {
        bail!("ffmpeg không đọc được file này");
    }
    wwise::doc_wav(&std::fs::read(&ra)?)
}

fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

/// Đổi tần số bằng nội suy sinc có cửa sổ Blackman (giữ tiếng cao, chống răng cưa khi hạ).
fn doi_tan_so(x: &[f32], tu: u32, den: u32) -> Vec<f32> {
    if tu == den || x.len() < 2 {
        return x.to_vec();
    }
    use std::f64::consts::PI;
    let cat = 0.97 * (den as f64 / tu as f64).min(1.0);
    let nua = 24.0 / cat;
    let n = (x.len() as f64 * den as f64 / tu as f64) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * tu as f64 / den as f64;
            let dau = (p - nua).ceil().max(0.0) as usize;
            let cuoi = ((p + nua).floor() as usize).min(x.len() - 1);
            let (mut tong, mut trong_so) = (0f64, 0f64);
            for (k, v) in x.iter().enumerate().take(cuoi + 1).skip(dau) {
                let d = p - k as f64;
                let t = PI * cat * d;
                let sinc = if t.abs() < 1e-9 { 1.0 } else { t.sin() / t };
                let u = PI * d / nua;
                let h = sinc * (0.42 + 0.5 * u.cos() + 0.08 * (2.0 * u).cos());
                tong += h * *v as f64;
                trong_so += h;
            }
            (tong / trong_so.max(1e-9)) as f32
        })
        .collect()
}

/// Lọc thông cao 2 cực (Butterworth) – bỏ tiếng ù / gió dưới `fc` Hz.
fn loc_cao(x: &mut [f32], sr: u32, fc: f64) {
    let w = 2.0 * std::f64::consts::PI * fc / sr as f64;
    let (cs, sn) = (w.cos(), w.sin());
    let al = sn / std::f64::consts::SQRT_2;
    let a0 = 1.0 + al;
    let b0 = (1.0 + cs) / 2.0 / a0;
    let b1 = -(1.0 + cs) / a0;
    let b2 = b0;
    let a1 = -2.0 * cs / a0;
    let a2 = (1.0 - al) / a0;
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    for v in x.iter_mut() {
        let x0 = *v as f64;
        let y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        (x2, x1, y2, y1) = (x1, x0, y1, y0);
        *v = y0 as f32;
    }
}

/// Bỏ lặng đầu / cuối, rút các khoảng lặng giữa quá dài còn 0,3 giây (khung 20 ms).
fn bo_lang(x: &[f32], sr: u32) -> Vec<f32> {
    let kh = (sr as usize / 50).max(1);
    let e: Vec<f64> = x.chunks(kh).map(rms).collect();
    let dinh = e.iter().cloned().fold(0.0, f64::max);
    if dinh < 0.003 {
        return Vec::new();
    }
    let nguong = (dinh * 0.06).max(0.004);
    let co: Vec<bool> = e.iter().map(|v| *v > nguong).collect();
    let (Some(dau), Some(cuoi)) = (co.iter().position(|&c| c), co.iter().rposition(|&c| c)) else {
        return Vec::new();
    };
    let toi_da = 25usize; // 0,5 s
    let giu = 15usize; // 0,3 s
    let mut ra: Vec<f32> = Vec::new();
    let mut i = dau;
    while i <= cuoi {
        if co[i] {
            ra.extend_from_slice(&x[i * kh..((i + 1) * kh).min(x.len())]);
            i += 1;
        } else {
            let mut j = i;
            while j <= cuoi && !co[j] {
                j += 1;
            }
            let dai = (j - i).min(if j - i > toi_da { giu } else { j - i });
            ra.extend_from_slice(&x[i * kh..((i + dai) * kh).min(x.len())]);
            i = j;
        }
    }
    ra
}

/// Đoạn người dùng chọn → (giây bắt đầu, giây kết thúc). `ket_thuc` <= 0 = lấy 8 giây kể từ
/// `bat_dau` (hoặc tới hết file). Đoạn dài hơn 8 giây bị từ chối để nghe đúng thứ model dùng.
pub fn doan_chon(bat_dau: f64, ket_thuc: f64, tong: f64) -> Result<(f64, f64)> {
    let a = bat_dau.max(0.0);
    if a >= tong {
        bail!("giây bắt đầu vượt quá độ dài file ({tong:.1} giây)");
    }
    if ket_thuc <= 0.0 {
        return Ok((a, (a + GIAY_TOI_DA).min(tong)));
    }
    if ket_thuc <= a {
        bail!("giây kết thúc phải lớn hơn giây bắt đầu");
    }
    let b = ket_thuc.min(tong);
    if b - a > GIAY_TOI_DA + 0.05 {
        bail!(
            "đoạn chọn dài {:.1} giây – tối đa {GIAY_TOI_DA:.0} giây (model bỏ phần sau)",
            b - a
        );
    }
    Ok((a, b))
}

/// Đoạn gốc đã chọn, chưa xử lý: (mẫu, tần số, giây bắt đầu, giây kết thúc).
pub fn cat_doan_goc(p: &Path, bat_dau: f64, ket_thuc: f64) -> Result<(Vec<f32>, u32, f64, f64)> {
    let (x, sr) = doc_nguon(p)?;
    let (a, b) = doan_chon(bat_dau, ket_thuc, x.len() as f64 / sr as f64)?;
    let i = ((a * sr as f64) as usize).min(x.len());
    let j = ((b * sr as f64) as usize).min(x.len());
    Ok((x[i..j].to_vec(), sr, a, b))
}

/// Giọng mẫu sạch từ đoạn [bat_dau, ket_thuc] giây (ket_thuc <= 0 = hết file). Mono 48 kHz,
/// giữ tối đa 8 giây tiếng nói đầu tiên.
pub fn chuan_bi(x: &[f32], sr: u32, bat_dau: f64, ket_thuc: f64) -> Result<Vec<f32>> {
    let a = ((bat_dau.max(0.0) * sr as f64) as usize).min(x.len());
    let b = if ket_thuc > bat_dau {
        ((ket_thuc * sr as f64) as usize).min(x.len())
    } else {
        x.len()
    };
    if b <= a {
        bail!("đoạn cắt trống – kiểm tra giây bắt đầu / kết thúc");
    }
    let b = b.min(a + (GIAY_XU_LY * sr as f64) as usize);
    let mut y = doi_tan_so(&x[a..b], sr, TAN_SO);
    loc_cao(&mut y, TAN_SO, 70.0);
    let mut y = bo_lang(&y, TAN_SO);
    if (y.len() as f64) < 1.5 * TAN_SO as f64 {
        bail!("đoạn có tiếng nói quá ngắn (cần ít nhất ~3 giây, tốt nhất 6–8 giây rõ tiếng, không nhạc nền)");
    }
    y.truncate((GIAY_TOI_DA * TAN_SO as f64) as usize);
    let r = rms(&y);
    if r > 1e-5 {
        let g = (RMS_DICH / r) as f32;
        for v in y.iter_mut() {
            let s = *v * g;
            *v = if s.abs() <= 0.85 {
                s
            } else {
                s.signum() * (0.85 + 0.15 * ((s.abs() - 0.85) / 0.15).tanh())
            };
        }
    }
    Ok(y)
}

/// Giọng mẫu sạch từ đoạn người dùng chọn trong file. → (mẫu, giây bắt đầu, giây kết thúc).
pub fn chuan_bi_doan(p: &Path, bat_dau: f64, ket_thuc: f64) -> Result<(Vec<f32>, f64, f64)> {
    let (x, sr, a, b) = cat_doan_goc(p, bat_dau, ket_thuc)?;
    Ok((chuan_bi(&x, sr, 0.0, 0.0)?, a, b))
}

pub fn thong_ke(y: &[f32]) -> (f64, f64) {
    (y.len() as f64 / TAN_SO as f64, rms(y))
}

/// Đọc câu `chu` bằng giọng mẫu này (VieNeu), bật / tắt khử ồn giọng mẫu. → file WAV kết quả.
pub fn nghe_thu(
    mau: &[f32],
    chu: &str,
    khu_on: bool,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
) -> Result<Option<PathBuf>> {
    let tam = duong_dan::du_lieu().join("tam").join("clone_thu");
    let _ = std::fs::remove_dir_all(&tam);
    std::fs::create_dir_all(&tam)?;
    let mau_wav = tam.join("mau.wav");
    wwise::ghi_wav16(&mau_wav, mau, TAN_SO)?;
    let chu = super::phien_am::doc_duoc(chu.trim());
    if chu.is_empty() {
        bail!("chưa nhập câu để đọc thử");
    }
    let nhom = gv::Nhom {
        ten: "thu".into(),
        mau: mau_wav,
        ra: tam.join("ra"),
        rms: RMS_DICH,
        ds: vec![("thu".into(), chu, 0.0)],
    };
    let xong = gv::chay_tuy_chon(&[nhom], &tam, 1.4, Some(khu_on), dung, &|_, _, s| {
        bao(&format!("VieNeu đang đọc: {}", s.trim_start_matches(" • ")))
    })?;
    let ra = tam.join("ra").join("thu.wav");
    if !xong {
        return Ok(None);
    }
    if ra.is_file() {
        Ok(Some(ra))
    } else {
        Err(anyhow!(
            "VieNeu không tạo được giọng – xem {}",
            tam.join("vieneu_nhat_ky.txt").display()
        ))
    }
}

/// Lưu giọng mẫu vào kho (không ghi đè file đã có, trừ khi `ghi_de`). → đường dẫn file.
pub fn luu(ten: &str, mau: &[f32], ghi_de: bool) -> Result<PathBuf> {
    let ten: String = ten
        .trim()
        .trim_end_matches(".wav")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if ten.is_empty() {
        bail!("chưa đặt tên giọng");
    }
    let p = kho_giong().join(format!("{ten}.wav"));
    if p.exists() && !ghi_de {
        bail!("đã có giọng tên {ten}.wav trong kho – đặt tên khác hoặc bấm ghi đè");
    }
    wwise::ghi_wav16(&p, mau, TAN_SO)?;
    Ok(p)
}

fn tep_phan_bo() -> PathBuf {
    kho_giong().join("phan_bo.json")
}

pub fn doc_phan_bo() -> serde_json::Value {
    std::fs::read(tep_phan_bo())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

/// Gán giọng `file` cho `nguoi` ở phần `phan` ("A", "B", "TR2013"). Sao lưu phan_bo.json 1 lần,
/// ghi nhớ người đã gán tay (`_tay`) để app không tự đổi giới tính của họ.
pub fn gan(phan: &str, nguoi: &str, file: &str) -> Result<()> {
    let nguoi = nguoi.trim();
    if nguoi.is_empty() || file.is_empty() {
        bail!("chưa chọn người nói hoặc giọng");
    }
    let tep = tep_phan_bo();
    let sao = PathBuf::from(format!("{}.truoc_gan_tay", tep.display()));
    if tep.is_file() && !sao.exists() {
        std::fs::copy(&tep, &sao)?;
    }
    let mut pb = doc_phan_bo();
    let goc = pb
        .as_object_mut()
        .ok_or_else(|| anyhow!("phan_bo.json hỏng"))?;
    let ds = goc.entry(phan).or_insert_with(|| serde_json::json!({}));
    ds.as_object_mut()
        .ok_or_else(|| anyhow!("phan_bo.json hỏng"))?
        .insert(nguoi.into(), file.into());
    if phan != "TR2013" {
        let tay = goc.entry("_tay").or_insert_with(|| serde_json::json!({}));
        let l = tay
            .as_object_mut()
            .ok_or_else(|| anyhow!("phan_bo.json hỏng"))?
            .entry(phan)
            .or_insert_with(|| serde_json::json!([]));
        if let Some(a) = l.as_array_mut() {
            if !a.iter().any(|v| v.as_str() == Some(nguoi)) {
                a.push(nguoi.into());
                a.sort_by_key(|v| v.as_str().unwrap_or("").to_string());
            }
        }
    }
    let t = PathBuf::from(format!("{}.tam", tep.display()));
    std::fs::write(&t, serde_json::to_vec_pretty(&pb)?)?;
    std::fs::rename(&t, &tep)?;
    Ok(())
}

/// Người nói đã có trong phan_bo.json của phần `phan` (gợi ý khi gán).
pub fn nguoi_da_co(phan: &str) -> Vec<String> {
    doc_phan_bo()
        .get(phan)
        .and_then(|v| v.as_object())
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

/// Đích lưu gán giọng cho một game/phần trong trang Clone giọng & Thêm giọng mẫu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DichGan {
    /// Ghi vào `phan_bo.json` theo khóa ("A", "B", "TR2013").
    PhanBo(String),
    /// Ghi vào `<thu_muc_lv>/gan.json` của game dùng Lồng tiếng game chung.
    ThuMucLv(PathBuf),
}

/// Một mục game/phần xuất hiện trong danh sách "Game / phần".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MucGan {
    pub ten: String,
    pub dich: DichGan,
}

fn co_thu_muc_khac_rong(p: &Path) -> bool {
    p.is_dir() && std::fs::read_dir(p).is_ok_and(|mut it| it.next().is_some())
}

fn game_da_viet_hoa(thu_muc_game: &Path) -> bool {
    if co_thu_muc_khac_rong(&super::do_file::thu_muc_viec(thu_muc_game)) {
        return true;
    }
    let ten = super::rpg_maker::ten_thu_muc(thu_muc_game);
    let goc = duong_dan::viet_hoa_game();
    ["unreal_", "rpgmaker_", "renpy_", "godot_", "unity_"]
        .iter()
        .any(|p| co_thu_muc_khac_rong(&goc.join(format!("{p}{ten}"))))
}

fn chuan_hoa_duong_dan(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// Danh sách game/phần có thể gán giọng:
/// - 3 mục sẵn có (Crimson Desert A/B, Tomb Raider 2013)
/// - Mọi game trên máy đã xuất/quét file giọng nói (`clips.json` / `gan.json`) hoặc đã Việt hóa
/// - Mọi thư mục game trong `<ổ>:\DichGame_LongTieng\Chung\*` đã có `clips.json` hoặc `gan.json`
pub fn danh_sach_muc_gan() -> Vec<MucGan> {
    let mut ds = vec![
        MucGan {
            ten: "Crimson Desert – nhân vật có tên (A)".into(),
            dich: DichGan::PhanBo("A".into()),
        },
        MucGan {
            ten: "Crimson Desert – dân thường (B)".into(),
            dich: DichGan::PhanBo("B".into()),
        },
        MucGan {
            ten: "Tomb Raider (2013)".into(),
            dich: DichGan::PhanBo("TR2013".into()),
        },
    ];

    let mut da_them: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut dong_them: Vec<MucGan> = Vec::new();

    for g in super::tim_game::tim_tat_ca() {
        let lv = super::long_tieng_chung::thu_muc_lv(
            &super::tomb_raider::thu_muc_lam_viec(&g.thu_muc),
            &g.ten,
        );
        let co_giong = lv.join("clips.json").is_file() || lv.join("gan.json").is_file();
        let co_vh = game_da_viet_hoa(&g.thu_muc);
        if !co_giong && !co_vh {
            continue;
        }
        let khoa = chuan_hoa_duong_dan(&lv);
        if da_them.insert(khoa) {
            let nhan = match (co_giong, co_vh) {
                (true, true) => format!("{} (đã quét giọng · Việt hóa)", g.ten),
                (true, false) => format!("{} (đã quét giọng)", g.ten),
                (false, true) => format!("{} (đã Việt hóa)", g.ten),
                (false, false) => g.ten.clone(),
            };
            dong_them.push(MucGan {
                ten: nhan,
                dich: DichGan::ThuMucLv(lv),
            });
        }
    }

    // Quét thêm các thư mục đã xuất giọng trong Chung (kể cả khi game không còn nằm ở vị trí tự tìm)
    let mut goc_chung: Vec<PathBuf> = Vec::new();
    if let Some(cha) = kho_giong().parent() {
        goc_chung.push(cha.join("Chung"));
    }
    goc_chung.push(duong_dan::du_lieu().join("Chung"));
    for o in "GFEDCHIJK".chars() {
        goc_chung.push(PathBuf::from(format!(r"{o}:\DichGame_LongTieng\Chung")));
    }
    let mut goc_da_quet: std::collections::HashSet<String> = std::collections::HashSet::new();
    for goc in goc_chung {
        if !goc_da_quet.insert(chuan_hoa_duong_dan(&goc)) || !goc.is_dir() {
            continue;
        }
        for e in std::fs::read_dir(&goc).into_iter().flatten().flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            if !p.join("clips.json").is_file() && !p.join("gan.json").is_file() {
                continue;
            }
            if da_them.insert(chuan_hoa_duong_dan(&p)) {
                let ten = p
                    .file_name()
                    .map(|s| s.to_string_lossy().replace('_', " "))
                    .unwrap_or_else(|| "Game".into());
                dong_them.push(MucGan {
                    ten: format!("{} (đã quét giọng)", ten.trim()),
                    dich: DichGan::ThuMucLv(p),
                });
            }
        }
    }

    dong_them.sort_by_key(|m| m.ten.to_lowercase());
    ds.extend(dong_them);
    ds
}

/// Danh sách người nói đã có của một `DichGan` (dùng cho gợi ý chọn người nói).
pub fn nguoi_da_co_muc(dich: &DichGan) -> Vec<String> {
    match dich {
        DichGan::PhanBo(k) => nguoi_da_co(k),
        DichGan::ThuMucLv(lv) => {
            let mut tap: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            if let Ok(b) = std::fs::read(lv.join("clips.json")) {
                if let Ok(clips) = serde_json::from_slice::<Vec<super::long_tieng_chung::Clip>>(&b) {
                    for c in clips {
                        if !c.nguoi.trim().is_empty() {
                            tap.insert(c.nguoi);
                        }
                    }
                }
            }
            if let Ok(b) = std::fs::read(lv.join("gan.json")) {
                if let Ok(m) = serde_json::from_slice::<BTreeMap<String, String>>(&b) {
                    for k in m.into_keys() {
                        if !k.trim().is_empty() {
                            tap.insert(k);
                        }
                    }
                }
            }
            tap.into_iter().collect()
        }
    }
}

/// Đọc bảng gán hiện tại (người nói → file giọng) của một `DichGan`.
pub fn doc_gan_muc(dich: &DichGan) -> BTreeMap<String, String> {
    match dich {
        DichGan::PhanBo(k) => doc_phan_bo()
            .get(k)
            .and_then(|v| v.as_object())
            .map(|o| {
                o.iter()
                    .filter_map(|(n, v)| v.as_str().map(|s| (n.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
        DichGan::ThuMucLv(lv) => std::fs::read(lv.join("gan.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default(),
    }
}

/// Gán giọng `file` cho `nguoi` ở `dich` (ghi vào `phan_bo.json` hoặc `<thu_muc_lv>/gan.json`).
pub fn gan_muc(dich: &DichGan, nguoi: &str, file: &str) -> Result<()> {
    match dich {
        DichGan::PhanBo(k) => gan(k, nguoi, file),
        DichGan::ThuMucLv(lv) => {
            let nguoi = nguoi.trim();
            if nguoi.is_empty() || file.is_empty() {
                bail!("chưa chọn người nói hoặc giọng");
            }
            std::fs::create_dir_all(lv)?;
            let tep = lv.join("gan.json");
            let mut m: BTreeMap<String, String> = std::fs::read(&tep)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            m.insert(nguoi.to_string(), file.to_string());
            let t = PathBuf::from(format!("{}.tam", tep.display()));
            std::fs::write(&t, serde_json::to_vec_pretty(&m)?)?;
            std::fs::rename(&t, &tep)?;
            Ok(())
        }
    }
}

// ---------------- nhập nhiều giọng cùng lúc ----------------

#[derive(Default, Debug)]
pub struct KetQuaNhap {
    /// giọng đã thêm vào kho (tên file)
    pub them: Vec<String>,
    /// bỏ qua vì đã có trong kho
    pub bo_qua: Vec<String>,
    /// lỗi: (file, lý do)
    pub loi: Vec<(String, String)>,
}

/// Mọi file âm thanh trong một thư mục (kể cả thư mục con).
pub fn tim_am_thanh(thu_muc: &Path) -> Vec<PathBuf> {
    let mut ra = Vec::new();
    let mut cho = vec![thu_muc.to_path_buf()];
    while let Some(d) = cho.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                cho.push(p);
            } else if p.extension().is_some_and(|x| {
                ["wav", "mp3", "m4a", "ogg", "flac", "aac", "opus"]
                    .contains(&x.to_string_lossy().to_lowercase().as_str())
            }) {
                ra.push(p);
            }
        }
    }
    ra.sort();
    ra
}

/// "Đức_Trí__2_gap_rut" → ("Đức_Trí", 2, "gap_rut"): bộ 3 mẫu cảm xúc của cùng một giọng.
fn tach_bo(stem: &str) -> Option<(String, usize, &'static str)> {
    for (hau, loai) in [
        ("binh_thuong", "binh_thuong"),
        ("gap_rut", "gap_rut"),
        ("buon", "buon"),
    ] {
        let Some(dau) = stem.strip_suffix(hau) else {
            continue;
        };
        let dau = dau.trim_end_matches('_');
        let (ten, so) = dau.rsplit_once('_')?;
        let so: usize = so.parse().ok().filter(|n| (1..=3).contains(n))?;
        let ten = ten.trim_end_matches('_');
        return (!ten.is_empty()).then(|| (ten.to_string(), so, loai));
    }
    None
}

fn xu_ly_file(p: &Path) -> Result<Vec<f32>> {
    let (x, ts) = doc_nguon(p)?;
    chuan_bi(&x, ts, 0.0, 0.0)
}

/// Thêm nhiều file vào kho giọng cùng lúc.
/// - File tên dạng `<Giọng>__1_binh_thuong` / `__2_gap_rut` / `__3_buon` được gom thành MỘT giọng
///   (`<Giọng>.wav` + `<Giọng>_gap_rut.wav` + `<Giọng>_buon.wav`); `chinh` (1..3) là mẫu làm giọng chính.
/// - File khác: mỗi file một giọng, tên theo tên file.
pub fn nhap_nhieu(
    files: &[PathBuf],
    chinh: usize,
    ghi_de: bool,
    bao: &dyn Fn(&str, usize, usize),
) -> KetQuaNhap {
    let mut kq = KetQuaNhap::default();
    let mut bo: BTreeMap<String, BTreeMap<usize, PathBuf>> = BTreeMap::new();
    let mut le: Vec<&PathBuf> = Vec::new();
    for p in files {
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        match tach_bo(&stem) {
            Some((ten, so, _)) => {
                bo.entry(ten).or_default().insert(so, p.clone());
            }
            None => le.push(p),
        }
    }
    let tong = bo.len() + le.len();
    let mut xong = 0;
    let luu_mot = |ten: &str, p: &Path, kq: &mut KetQuaNhap| {
        let ten_file = format!("{}.wav", sach_ten(ten));
        match xu_ly_file(p).and_then(|m| luu(ten, &m, ghi_de)) {
            Ok(_) => kq.them.push(ten_file),
            Err(e) if e.to_string().contains("đã có giọng") => kq.bo_qua.push(ten_file),
            Err(e) => kq.loi.push((p.display().to_string(), e.to_string())),
        }
    };
    for (ten, mau) in &bo {
        bao(&format!("Đang thêm giọng {ten}"), xong, tong);
        let loai = |n: usize| match n {
            1 => "binh_thuong",
            2 => "gap_rut",
            _ => "buon",
        };
        let goc = mau.get(&chinh).or_else(|| mau.values().next()).cloned();
        if let Some(g) = goc {
            luu_mot(ten, &g, &mut kq);
        }
        // mẫu cảm xúc đi kèm: gấp rút / buồn (mẫu nào chưa có thì dùng lại mẫu chính khi lồng)
        for (n, p) in mau {
            let hau = loai(*n);
            if hau == "binh_thuong" && *n == chinh {
                continue;
            }
            if hau == "binh_thuong" {
                continue; // đã dùng mẫu chính
            }
            luu_mot(&format!("{ten}_{hau}"), p, &mut kq);
        }
        xong += 1;
    }
    for p in le {
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        bao(&format!("Đang thêm giọng {stem}"), xong, tong);
        luu_mot(&stem, p, &mut kq);
        xong += 1;
    }
    bao("Xong", tong, tong);
    kq
}

fn sach_ten(ten: &str) -> String {
    ten.trim()
        .trim_end_matches(".wav")
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Xóa một giọng khỏi kho (chỉ file .wav của giọng đó).
pub fn xoa(file: &str) -> Result<()> {
    if file.contains(['/', '\\']) || !file.to_lowercase().ends_with(".wav") {
        bail!("tên file không hợp lệ");
    }
    std::fs::remove_file(kho_giong().join(file))?;
    Ok(())
}

/// Thời lượng (giây) ước tính của file wav 16 bit trong kho.
pub fn giay_cua(file: &str) -> f64 {
    std::fs::read(kho_giong().join(file))
        .ok()
        .and_then(|b| wwise::doc_wav(&b).ok())
        .map(|(x, ts)| x.len() as f64 / ts as f64)
        .unwrap_or(0.0)
}

#[cfg(test)]
mod test {
    use super::*;

    fn tieng(ts: u32, giay: f64, bien: f32) -> Vec<f32> {
        (0..(ts as f64 * giay) as usize)
            .map(|i| {
                bien * (i as f32 * 2.0 * std::f32::consts::PI * 200.0 / ts as f32).sin()
                    * (1.0 + 0.5 * (i as f32 * 0.001).sin())
            })
            .collect()
    }

    #[test]
    fn chuan_bi_cat_va_bo_lang() {
        let mut x = vec![0f32; 44100]; // 1 s lặng
        x.extend(tieng(44100, 5.0, 0.3));
        x.extend(vec![0f32; 44100 * 3]); // 3 s lặng
        x.extend(tieng(44100, 2.0, 0.3));
        let y = chuan_bi(&x, 44100, 0.0, 0.0).unwrap();
        let (giay, r) = thong_ke(&y);
        // 5 + 0,3 (lặng rút gọn) + 2 ≈ 7,3 s
        assert!((7.0..7.8).contains(&giay), "{giay}");
        assert!((r - RMS_DICH).abs() < 0.02, "{r}");
        // cắt giây 1–6 chỉ còn đoạn tiếng đầu
        let z = chuan_bi(&x, 44100, 1.0, 6.0).unwrap();
        assert!((4.5..5.2).contains(&thong_ke(&z).0));
        assert!(chuan_bi(&x, 44100, 7.0, 7.5).is_err());
    }

    #[test]
    fn doan_chon_toi_da_8_giay() {
        assert_eq!(doan_chon(0.0, 0.0, 30.0).unwrap(), (0.0, 8.0));
        assert_eq!(doan_chon(25.0, 0.0, 30.0).unwrap(), (25.0, 30.0));
        assert_eq!(doan_chon(2.0, 9.5, 30.0).unwrap(), (2.0, 9.5));
        assert_eq!(doan_chon(2.0, 99.0, 7.0).unwrap(), (2.0, 7.0));
        assert!(doan_chon(0.0, 12.0, 30.0).is_err());
        assert!(doan_chon(5.0, 4.0, 30.0).is_err());
        assert!(doan_chon(31.0, 0.0, 30.0).is_err());
    }

    #[test]
    fn giong_mau_48k_toi_da_8_giay() {
        let y = chuan_bi(&tieng(48000, 20.0, 0.3), 48000, 0.0, 0.0).unwrap();
        assert_eq!(y.len(), 8 * 48000);
    }

    #[test]
    fn doi_tan_so_giu_tieng_cao_va_chong_rang_cua() {
        let song = |sr: u32, f: f32| -> Vec<f32> {
            (0..sr as usize)
                .map(|i| 0.5 * (i as f32 * 2.0 * std::f32::consts::PI * f / sr as f32).sin())
                .collect()
        };
        // 44,1 → 48 kHz: tiếng 15 kHz còn gần nguyên độ to
        let y = doi_tan_so(&song(44100, 15000.0), 44100, 48000);
        assert_eq!(y.len(), 48000);
        assert!((rms(&y[1000..47000]) - 0.3536).abs() < 0.02, "{}", rms(&y));
        // 96 → 48 kHz: tiếng 30 kHz (trên ngưỡng) phải bị chặn
        let z = doi_tan_so(&song(96000, 30000.0), 96000, 48000);
        assert!(rms(&z[1000..47000]) < 0.02, "{}", rms(&z));
    }

    #[test]
    fn tach_bo_mau_cam_xuc() {
        assert_eq!(
            tach_bo("Đức_Trí__2_gap_rut"),
            Some(("Đức_Trí".into(), 2, "gap_rut"))
        );
        assert_eq!(
            tach_bo("Mỹ_Duyên__1_binh_thuong"),
            Some(("Mỹ_Duyên".into(), 1, "binh_thuong"))
        );
        assert_eq!(
            tach_bo("Thục_Đoan__3_buon"),
            Some(("Thục_Đoan".into(), 3, "buon"))
        );
        assert_eq!(tach_bo("nam_chinh"), None);
        assert_eq!(tach_bo("giong_gap_rut"), None);
    }

    #[test]
    fn loc_cao_bo_tieng_u() {
        let mut u = tieng(24000, 1.0, 0.5);
        let mut thap: Vec<f32> = (0..24000)
            .map(|i| 0.5 * (i as f32 * 2.0 * std::f32::consts::PI * 20.0 / 24000.0).sin())
            .collect();
        loc_cao(&mut thap, 24000, 70.0);
        loc_cao(&mut u, 24000, 70.0);
        assert!(rms(&thap[4000..]) < 0.05, "{}", rms(&thap[4000..]));
        assert!(rms(&u[4000..]) > 0.2);
    }

    /// Thật: FILE=<wav/mp3> cargo test --release -- --ignored clone_that --nocapture
    #[test]
    #[ignore]
    fn clone_that() {
        let (x, ts) = doc_nguon(Path::new(&std::env::var("FILE").unwrap())).unwrap();
        let y = chuan_bi(&x, ts, 0.0, 0.0).unwrap();
        println!("mẫu {:?}", thong_ke(&y));
        let dung = AtomicBool::new(false);
        let ra = nghe_thu(
            &y,
            "Xin chào, tôi là Kliff. Hãy cẩn thận phía trước.",
            true,
            &dung,
            &|s| println!("{s}"),
        )
        .unwrap()
        .unwrap();
        let (z, zs) = wwise::doc_wav(&std::fs::read(ra).unwrap()).unwrap();
        println!("đọc thử {:.1}s {zs}Hz", z.len() as f64 / zs as f64);
        assert!(z.len() as u32 > zs);
    }

    /// Nhập thư mục mẫu vào kho thật: DIR=<thư mục> CHINH=2 cargo test --release -- --ignored nhap_thu_muc_that --nocapture
    #[test]
    #[ignore]
    fn nhap_thu_muc_that() {
        let d = PathBuf::from(std::env::var("DIR").unwrap());
        let chinh = std::env::var("CHINH")
            .ok()
            .and_then(|x| x.parse().ok())
            .unwrap_or(2);
        let files = tim_am_thanh(&d);
        println!("{} file", files.len());
        let kq = nhap_nhieu(&files, chinh, false, &|s, a, b| println!("{a}/{b} {s}"));
        println!(
            "thêm {:?}
bỏ qua {:?}
lỗi {:?}",
            kq.them, kq.bo_qua, kq.loi
        );
        assert!(kq.loi.is_empty());
    }
}
