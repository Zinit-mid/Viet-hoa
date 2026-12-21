//! Âm lượng tiếng lồng (game) và giọng thuyết minh (phim): người dùng chỉnh thêm/bớt dB,
//! có giới hạn mềm để tăng to mà không vỡ tiếng. Lưu trong thư mục cấu hình (file .txt nhỏ).

use std::path::{Path, PathBuf};

use eframe::egui;

use crate::{cau_hinh, giong_doc};

pub const THAP: f64 = -12.0;
pub const CAO: f64 = 18.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Loai {
    Game,
    Phim,
}

fn ten_file(l: Loai) -> &'static str {
    match l {
        Loai::Game => "am_luong_long_tieng_game.txt",
        Loai::Phim => "am_luong_thuyet_minh_phim.txt",
    }
}

/// Số dB thêm (0 = như cũ).
pub fn doc(l: Loai) -> f64 {
    cau_hinh::doc_khoa(ten_file(l))
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|v| v.round().clamp(THAP, CAO))
        .unwrap_or(0.0)
}

pub fn luu(l: Loai, db: f64) {
    let _ = cau_hinh::luu_khoa(ten_file(l), &format!("{}", db.round() as i64));
}

pub fn phan_tram(db: f64) -> f64 {
    10f64.powf(db / 20.0) * 100.0
}

/// Nhân `db` rồi giới hạn mềm (tanh trên ngưỡng 0.85) để không vỡ tiếng; luôn kẹp trong [-1, 1].
pub fn tang(x: &mut [f32], db: f64) {
    if db != 0.0 {
        let g = 10f64.powf(db / 20.0) as f32;
        let t = 0.85f32;
        for v in x.iter_mut() {
            let s = *v * g;
            let a = s.abs();
            *v = if a <= t {
                s
            } else {
                s.signum() * (t + (1.0 - t) * ((a - t) / (1.0 - t)).tanh())
            };
        }
    }
    x.iter_mut().for_each(|v| *v = v.clamp(-1.0, 1.0));
}

/// Bộ lọc ffmpeg tương ứng (tăng/giảm + chặn đỉnh, không tự chuẩn hóa). None nếu 0 dB.
pub fn loc_ffmpeg(db: f64) -> Option<String> {
    (db != 0.0).then(|| format!("volume={db:.1}dB,alimiter=limit=0.95:level=0"))
}

/// File .wav tiếng lồng mới nhất trong các thư mục `goc` (chỉ file nằm dưới một thư mục tên "wav",
/// tìm sâu tối đa 5 cấp, bỏ qua thư mục "tam").
pub fn tim_mau(goc: &[PathBuf]) -> Option<PathBuf> {
    fn quet(
        d: &Path,
        sau: u32,
        trong_wav: bool,
        tot: &mut Option<(std::time::SystemTime, PathBuf)>,
    ) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let ten = e.file_name().to_string_lossy().to_lowercase();
            if p.is_dir() {
                if sau > 0 && ten != "tam" {
                    quet(&p, sau - 1, trong_wav || ten == "wav", tot);
                }
            } else if trong_wav && ten.ends_with(".wav") {
                if let Ok(meta) = e.metadata() {
                    if meta.len() >= 2048 {
                        if let Ok(t) = meta.modified() {
                            if tot.as_ref().is_none_or(|(c, _)| t > *c) {
                                *tot = Some((t, p));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut tot = None;
    for d in goc {
        quet(d, 5, false, &mut tot);
    }
    tot.map(|(_, p)| p)
}

/// Phát `mau` sau khi áp `db` (gồm cả `nen_db` có sẵn của từng game). → thông báo lỗi nếu có.
pub fn nghe_thu(mau: &Path, db: f64) -> Result<(), String> {
    let b = std::fs::read(mau).map_err(|e| e.to_string())?;
    let (mut x, ts) = crate::viet_hoa::wwise::doc_wav(&b).map_err(|e| e.to_string())?;
    x.truncate(ts as usize * 12);
    tang(&mut x, db);
    let ra = std::env::temp_dir().join("viet_hoa_nghe_thu_am_luong.wav");
    giong_doc::dung_wav();
    crate::viet_hoa::wwise::ghi_wav16(&ra, &x, ts).map_err(|e| e.to_string())?;
    giong_doc::phat_wav(&ra);
    Ok(())
}

/// Thanh chỉnh âm lượng + nút Nghe thử. `nen_db`: mức tăng sẵn có của chỗ này (chỉ dùng khi nghe thử).
/// `noi_mau`: các thư mục chứa tiếng lồng đã làm (để lấy một câu nghe thử; rỗng = không có nút). → thông báo để hiện.
pub fn ve(
    ui: &mut egui::Ui,
    l: Loai,
    db: &mut f64,
    nen_db: f64,
    noi_mau: &[PathBuf],
) -> Option<String> {
    let mut tb = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(if l == Loai::Phim {
            "Âm lượng giọng thuyết minh:"
        } else {
            "Âm lượng tiếng lồng:"
        });
        let r = ui.add(
            egui::Slider::new(db, THAP..=CAO)
                .step_by(1.0)
                .custom_formatter(|v, _| format!("{v:+.0} dB"))
                .custom_parser(|s| {
                    s.trim()
                        .trim_end_matches("dB")
                        .trim_end_matches("db")
                        .trim()
                        .parse()
                        .ok()
                }),
        );
        ui.label(format!("≈ {:.0}%", phan_tram(*db)));
        if r.changed() {
            luu(l, *db);
        }
        if *db != 0.0 && ui.button("Mặc định").clicked() {
            *db = 0.0;
            luu(l, 0.0);
        }
        if !noi_mau.is_empty()
            && ui
                .button("▶ Nghe thử")
                .on_hover_text("Phát 1 câu đã lồng gần nhất với mức âm lượng đang chọn")
                .clicked()
        {
            tb = Some(match tim_mau(noi_mau) {
                None => "Chưa có câu nào đã lồng để nghe thử – bấm Lồng tiếng trước.".to_string(),
                Some(p) => match nghe_thu(&p, nen_db + *db) {
                    Ok(()) => format!(
                        "Đang phát thử câu đã lồng ({}) ở mức {:+.0} dB.",
                        p.file_name().unwrap_or_default().to_string_lossy(),
                        *db
                    ),
                    Err(e) => format!("Không phát được: {e}"),
                },
            });
        }
    });
    ui.small(
        "Tăng nếu tiếng lồng nhỏ (trên 100% có chống vỡ tiếng). Áp dụng cho lần lồng / xuất tiếp theo; \
         chỉ đổi âm lượng thì bấm lồng lại, các câu đã đọc không phải đọc lại.",
    );
    tb.filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tang_khong_vo_tieng() {
        let mut x = vec![0.0, 0.1, -0.5, 0.9, -1.0];
        tang(&mut x, 12.0);
        assert!(x.iter().all(|v| v.abs() <= 1.0));
        assert!((x[1] - 0.398).abs() < 0.01);
        // thứ tự độ lớn được giữ (không gập sóng)
        assert!(x[3] > x[1] && x[4] < x[2]);
        let mut y = vec![0.5f32];
        tang(&mut y, -6.0);
        assert!((y[0] - 0.2506).abs() < 0.001);
    }

    #[test]
    fn tim_cau_moi_nhat_trong_thu_muc_wav() {
        let d = std::env::temp_dir().join(format!("am_luong_tim_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("A/nv1/wav")).unwrap();
        std::fs::create_dir_all(d.join("A/nv1/tam/wav")).unwrap();
        std::fs::write(d.join("A/nv1/mau.wav"), b"x").unwrap();
        std::fs::write(d.join("A/nv1/tam/wav/b.wav"), b"x").unwrap();
        assert_eq!(tim_mau(std::slice::from_ref(&d)), None);
        std::fs::write(d.join("A/nv1/wav/c1.wav"), b"x").unwrap();
        assert_eq!(tim_mau(&[d.clone()]), Some(d.join("A/nv1/wav/c1.wav")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bo_loc_va_phan_tram() {
        assert_eq!(loc_ffmpeg(0.0), None);
        assert_eq!(
            loc_ffmpeg(6.0).unwrap(),
            "volume=6.0dB,alimiter=limit=0.95:level=0"
        );
        assert!((phan_tram(6.0) - 199.5).abs() < 0.5);
    }
}
