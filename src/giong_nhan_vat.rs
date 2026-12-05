//! Giọng giả lập theo nhân vật (thuyết minh nhiều giọng): lấy vài câu thoại gốc của từng người nói
//! (theo nhãn người nói của từng dòng phụ đề), cắt ra từ phim (hoặc từ giọng gốc đã tách khỏi nhạc nền),
//! ghép thành một giọng mẫu 3–8 giây rồi để VieNeu nhân bản giọng đó (`ref_audio`, cùng cách với
//! giọng trong kho). Người nói nào không đủ tiếng nói rõ thì dùng lại giọng đã chọn cho người đó.
//! Chỉ dùng cho xem phim cá nhân: không phát tán bản lồng giọng giả lập giọng diễn viên.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Result};

use crate::viet_hoa::{clone_giong, wwise};

/// Câu ngắn hơn chừng này thường là tiếng kêu / một chữ, không đủ để nghe ra giọng.
const NGAN_NHAT: f64 = 1.2;
/// Câu dài hơn chừng này hay bị lẫn người khác (phụ đề gộp), bỏ qua.
const DAI_NHAT: f64 = 12.0;
/// Bỏ chừng này giây ở hai đầu mỗi câu (mốc phụ đề lệch, dính tiếng người trước / sau).
const BO_DAU: f64 = 0.12;
/// Gom đủ chừng này giây thoại thô (sau còn bỏ lặng và cắt còn 8 giây).
const GOM_DU: f64 = 14.0;
const TOI_DA_CAU: usize = 6;

/// Chọn các câu của người nói `ten` để làm giọng mẫu: không trùng thời gian với câu của người khác,
/// dài vừa phải, ưu tiên câu dài. `doan` và `nguoi` cùng thứ tự. → các đoạn (bắt đầu, kết thúc) đã thu hẹp.
pub fn chon_doan(doan: &[(f64, f64)], nguoi: &[String], ten: &str) -> Vec<(f64, f64)> {
    let mut ung: Vec<(f64, f64)> = doan
        .iter()
        .zip(nguoi)
        .enumerate()
        .filter(|(_, (_, n))| n.as_str() == ten)
        .filter(|(_, ((a, b), _))| {
            let d = b - a;
            (NGAN_NHAT..=DAI_NHAT).contains(&d)
        })
        .filter(|(i, ((a, b), _))| {
            // không chồng lên câu của người khác (cách ít nhất 0,1 giây)
            !doan.iter().zip(nguoi).enumerate().any(|(j, ((c, d), n))| {
                j != *i && n.as_str() != ten && *c < b + 0.1 && *d > a - 0.1
            })
        })
        .map(|(_, ((a, b), _))| (a + BO_DAU, b - BO_DAU))
        .collect();
    ung.sort_by(|x, y| (y.1 - y.0).total_cmp(&(x.1 - x.0)));
    let mut chon = Vec::new();
    let mut tong = 0.0;
    for d in ung {
        if tong >= GOM_DU || chon.len() >= TOI_DA_CAU {
            break;
        }
        tong += d.1 - d.0;
        chon.push(d);
    }
    // giữ thứ tự thời gian cho tự nhiên
    chon.sort_by(|x, y| x.0.total_cmp(&y.0));
    chon
}

/// Cắt [a, b] giây của `nguon` (phim hoặc file giọng đã tách) ra mono 48 kHz.
fn cat(nguon: &Path, a: f64, b: f64) -> Result<Vec<f32>> {
    let mut c = Command::new(crate::thuyet_minh::ffbin("ffmpeg.exe"));
    crate::thuyet_minh::an(&mut c)
        .args([
            "-v",
            "error",
            "-ss",
            &format!("{a:.3}"),
            "-t",
            &format!("{:.3}", b - a),
            "-i",
        ])
        .arg(nguon)
        .args(["-vn", "-map", "0:a:0", "-ac", "1", "-ar"])
        .arg(clone_giong::TAN_SO.to_string())
        .args(["-f", "s16le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let o = c.output()?;
    if !o.status.success() {
        bail!("ffmpeg không cắt được đoạn {a:.1}–{b:.1} giây");
    }
    Ok(o.stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
        .collect())
}

/// Ghép các đoạn mono 48 kHz (cách nhau 0,15 giây lặng) rồi làm sạch như clone giọng: lọc 70 Hz,
/// bỏ lặng, chuẩn hóa độ to, giữ tối đa 8 giây.
pub fn ghep_mau(phan: &[Vec<f32>]) -> Result<Vec<f32>> {
    let lang = vec![0f32; clone_giong::TAN_SO as usize * 15 / 100];
    let mut x = Vec::new();
    for p in phan {
        x.extend_from_slice(p);
        x.extend_from_slice(&lang);
    }
    clone_giong::chuan_bi(&x, clone_giong::TAN_SO, 0.0, 0.0)
}

fn tao_mau(nguon: &Path, doan: &[(f64, f64)]) -> Result<Vec<f32>> {
    let phan = doan
        .iter()
        .map(|&(a, b)| cat(nguon, a, b))
        .collect::<Result<Vec<_>>>()?;
    ghep_mau(&phan)
}

// ---- Giọng giả lập cho lồng tiếng GAME (Crimson Desert, Tomb Raider, game có file thoại rời) ----

/// Ghi trong file đánh dấu nguồn giọng mẫu của một người nói: mẫu này là giọng giả lập từ giọng gốc.
pub const DAU_GIA_LAP: &str = "gia_lap v1";
const KHOA_GAME: &str = "gia_lap_giong_game.txt";

/// Công tắc chung cho mọi trang lồng tiếng game (mặc định tắt = như cũ, dùng giọng đã chọn).
pub fn gia_lap_game() -> bool {
    crate::cau_hinh::doc_khoa(KHOA_GAME).is_some_and(|s| s == "1")
}

pub fn dat_gia_lap_game(bat: bool) {
    let _ = crate::cau_hinh::luu_khoa(KHOA_GAME, if bat { "1" } else { "0" });
}

/// Ô bật / tắt trên thẻ lồng tiếng của các trang game.
pub fn ve_cong_tac(ui: &mut eframe::egui::Ui) {
    let mut b = gia_lap_game();
    if ui
        .checkbox(&mut b, "Giọng giả lập giống giọng gốc từng nhân vật")
        .on_hover_text(
            "Lấy vài câu thoại gốc của mỗi nhân vật làm giọng mẫu 8 giây để VieNeu nói tiếng Việt bằng giọng \
             giống nhân vật đó, thay cho giọng đã chọn. Nhân vật không đủ câu rõ tiếng thì dùng giọng đã chọn. \
             Crimson Desert: nhân vật đã ghim tay (_tay) giữ giọng đã ghim. Bật / tắt thì nhân vật đổi giọng \
             được đọc lại. Chỉ dùng chơi cá nhân, không phát tán bản lồng giả lập giọng diễn viên.",
        )
        .changed()
    {
        dat_gia_lap_game(b);
    }
}

/// Thứ tự thử các câu thoại gốc (theo thời lượng giây) để làm giọng mẫu: câu 3–9 giây dài trước,
/// rồi câu 1,2–3 giây / 9–12 giây. Tối đa 16 câu (bỏ câu hỏng / quá nhỏ khi giải mã).
pub fn thu_tu_cau(giay: &[f64]) -> Vec<usize> {
    let mut uu: Vec<usize> = (0..giay.len())
        .filter(|&i| (3.0..=9.0).contains(&giay[i]))
        .collect();
    uu.sort_by(|&a, &b| giay[b].total_cmp(&giay[a]));
    let mut phu: Vec<usize> = (0..giay.len())
        .filter(|&i| (NGAN_NHAT..3.0).contains(&giay[i]) || (giay[i] > 9.0 && giay[i] <= DAI_NHAT))
        .collect();
    phu.sort_by(|&a, &b| giay[b].total_cmp(&giay[a]));
    uu.extend(phu);
    uu.truncate(16);
    uu
}

/// Gom các câu gốc đã giải mã (mono 48 kHz, giải mã dần theo thứ tự `thu_tu_cau`) thành giọng mẫu:
/// bỏ câu < 1 giây hoặc quá nhỏ, đủ ~14 giây / 6 câu thì dừng, rồi `ghep_mau`. Mẫu được đưa về
/// độ to của giọng gốc (game dùng độ to mẫu để khớp độ to câu Việt: nhân vật nói nhỏ vẫn nói nhỏ).
pub fn gom_mau(cau: impl IntoIterator<Item = Vec<f32>>) -> Result<Vec<f32>> {
    let rms = |x: &[f32]| {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
    };
    let ts = clone_giong::TAN_SO as usize;
    let (mut phan, mut tong) = (Vec::new(), 0.0);
    for x in cau {
        let r = rms(&x);
        if x.len() < ts || r < 0.01 {
            continue;
        }
        tong += x.len() as f64 / ts as f64;
        phan.push(x);
        if tong >= GOM_DU || phan.len() >= TOI_DA_CAU {
            break;
        }
    }
    if phan.is_empty() {
        bail!("không có câu thoại gốc nào đủ rõ tiếng");
    }
    let r_goc = rms(&phan.concat());
    let mut y = ghep_mau(&phan)?;
    let dinh = y.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-6);
    let g = (r_goc / rms(&y).max(1e-6)).min(0.99 / dinh as f64) as f32;
    y.iter_mut().for_each(|v| *v *= g);
    Ok(y)
}

/// Kết quả: người nói → file giọng mẫu; các dòng ghi chú (người nào dùng lại giọng đã chọn và vì sao).
pub struct MauNhanVat {
    pub mau: HashMap<String, PathBuf>,
    pub ghi_chu: Vec<String>,
}

/// Tạo giọng mẫu cho mọi người nói có trong `nguoi`. `nguon` = file giọng gốc đã tách (sạch hơn)
/// hoặc chính file phim. Mẫu lưu ở `tm\giong_nhan_vat`.
pub fn tao_tat_ca(
    nguon: &Path,
    tm: &Path,
    doan: &[(f64, f64)],
    nguoi: &[String],
    bao: &dyn Fn(&str),
) -> Result<MauNhanVat> {
    let thu = tm.join("giong_nhan_vat");
    std::fs::create_dir_all(&thu)?;
    let ds: Vec<&String> = nguoi
        .iter()
        .filter(|n| !n.is_empty())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut kq = MauNhanVat {
        mau: HashMap::new(),
        ghi_chu: Vec::new(),
    };
    for (k, ten) in ds.iter().enumerate() {
        bao(&format!(
            "Giọng giả lập: đang lấy giọng gốc của {ten} ({}/{})...",
            k + 1,
            ds.len()
        ));
        let chon = chon_doan(doan, nguoi, ten);
        if chon.is_empty() {
            kq.ghi_chu.push(format!(
                "{ten}: không có câu nào nói riêng đủ dài → dùng giọng đã chọn"
            ));
            continue;
        }
        match tao_mau(nguon, &chon) {
            Ok(m) => {
                let p = thu.join(format!(
                    "{}.wav",
                    &format!("{:x}", md5::compute(ten.as_bytes()))[..12]
                ));
                wwise::ghi_wav16(&p, &m, clone_giong::TAN_SO)?;
                kq.mau.insert((*ten).clone(), p);
            }
            Err(e) => kq.ghi_chu.push(format!("{ten}: {e} → dùng giọng đã chọn")),
        }
    }
    // để người dùng nghe lại / chép vào kho giọng nếu thích
    let mut bang = BTreeMap::new();
    for (n, p) in &kq.mau {
        bang.insert(n.clone(), p.to_string_lossy().into_owned());
    }
    let _ = std::fs::write(
        thu.join("danh_sach.json"),
        serde_json::to_vec_pretty(&bang).unwrap_or_default(),
    );
    Ok(kq)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn bo_cau_trung_nguoi_khac_va_qua_ngan() {
        let doan = vec![
            (0.0, 3.0),
            (2.5, 5.0),
            (6.0, 6.5),
            (7.0, 11.0),
            (12.0, 14.0),
        ];
        let nguoi = n(&["Nam 1", "Nữ 1", "Nam 1", "Nam 1", "Nữ 1"]);
        let c = chon_doan(&doan, &nguoi, "Nam 1");
        // (0,3) trùng Nữ 1, (6,6.5) quá ngắn → chỉ còn (7,11)
        assert_eq!(c.len(), 1);
        assert!((c[0].0 - 7.12).abs() < 1e-9 && (c[0].1 - 10.88).abs() < 1e-9);
        let c = chon_doan(&doan, &nguoi, "Nữ 1");
        assert_eq!(c.len(), 1);
        assert!((c[0].0 - 12.12).abs() < 1e-9);
    }

    #[test]
    fn thu_tu_cau_game() {
        let g = [0.5, 4.0, 2.0, 8.5, 11.0, 30.0, 3.0];
        // 3–9 giây dài trước, rồi câu ngắn / dài vừa; bỏ 0,5 và 30 giây
        assert_eq!(thu_tu_cau(&g), vec![3, 1, 6, 4, 2]);
    }

    #[test]
    fn gom_mau_bo_cau_nho_va_ngan() {
        let ts = clone_giong::TAN_SO as usize;
        let song = |n: usize, a: f32| -> Vec<f32> {
            (0..n).map(|i| a * (i as f32 * 0.05).sin()).collect()
        };
        assert!(gom_mau(vec![song(ts / 2, 0.3), song(3 * ts, 0.001)]).is_err());
        let m = gom_mau(vec![
            song(ts / 2, 0.3),
            song(4 * ts, 0.3),
            song(5 * ts, 0.3),
        ])
        .unwrap();
        let giay = m.len() as f64 / ts as f64;
        assert!(giay > 5.0 && giay <= clone_giong::GIAY_TOI_DA + 1e-9);
    }

    #[test]
    fn uu_tien_cau_dai_va_giu_thu_tu() {
        let mut doan = Vec::new();
        let mut nguoi = Vec::new();
        for i in 0..20 {
            let a = i as f64 * 20.0;
            doan.push((a, a + 1.5 + (i % 5) as f64));
            nguoi.push("Nữ 1".to_string());
        }
        let c = chon_doan(&doan, &nguoi, "Nữ 1");
        let tong: f64 = c.iter().map(|d| d.1 - d.0).sum();
        assert!(tong >= GOM_DU && c.len() <= TOI_DA_CAU);
        assert!(c.windows(2).all(|w| w[0].0 < w[1].0));
        // câu dài nhất (5,5 giây) được chọn trước
        assert!(c.iter().all(|d| d.1 - d.0 > 3.0));
    }
}
