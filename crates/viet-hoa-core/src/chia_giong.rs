//! Tự động phân loại kho giọng mẫu và chia giọng cho nhân vật game theo giới tính, độ tuổi và cao độ F0.

use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GioiTinh {
    Nam,
    Nu,
    KhongRo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoTuoi {
    TreEm,
    Tre,
    TrungNien,
    Gia,
}

#[derive(Clone, Debug)]
pub struct HoSoGiong {
    pub file: String,
    pub gioi_tinh: GioiTinh,
    pub do_tuoi: DoTuoi,
    pub f0: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct HoSoNhanVat {
    pub ten: String,
    pub gioi_tinh: GioiTinh,
    pub do_tuoi: DoTuoi,
    pub f0: Option<f64>,
}

/// Bỏ dấu tiếng Việt và đưa về chữ thường có phân cách `_` để so khớp từ khóa tên file / nhân vật.
pub fn chuan_hoa_ten(s: &str) -> String {
    let mut ra = String::with_capacity(s.len() + 2);
    ra.push('_');
    for c in s.chars() {
        let base = match c {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ'
            | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ'
            | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É'
            | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ'
            | 'ớ' | 'ở' | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố'
            | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú'
            | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            'đ' | 'Đ' => 'd',
            x if x.is_ascii_alphanumeric() => x.to_ascii_lowercase(),
            _ => '_',
        };
        if base == '_' {
            if !ra.ends_with('_') {
                ra.push('_');
            }
        } else {
            ra.push(base);
        }
    }
    if !ra.ends_with('_') {
        ra.push('_');
    }
    ra
}

fn co_tu(chuan: &str, ds: &[&str]) -> bool {
    ds.iter().any(|k| chuan.contains(k))
}

fn doan_tu_ten(ten: &str) -> (GioiTinh, Option<DoTuoi>) {
    let t = chuan_hoa_ten(ten);
    let nu = co_tu(
        &t,
        &[
            "_be_gai_",
            "_nu_",
            "_gai_",
            "_co_",
            "_chi_",
            "_ba_",
            "_me_",
            "_em_gai_",
            "_thieu_nu_",
            "_phu_nu_",
            "_cu_ba_",
            "_female_",
            "_woman_",
            "_girl_",
            "_lady_",
            "_mom_",
            "_mother_",
            "_sister_",
            "_queen_",
            "_princess_",
            "_witch_",
            "_aunt_",
            "_grandma_",
            "_f_",
            "_fem_",
        ],
    );
    let nam = co_tu(
        &t,
        &[
            "_be_trai_",
            "_nam_",
            "_trai_",
            "_anh_",
            "_ong_",
            "_chu_",
            "_bac_",
            "_bo_",
            "_cha_",
            "_em_trai_",
            "_thanh_nien_",
            "_dan_ong_",
            "_lao_",
            "_cu_ong_",
            "_male_",
            "_man_",
            "_boy_",
            "_guy_",
            "_dad_",
            "_father_",
            "_brother_",
            "_king_",
            "_prince_",
            "_uncle_",
            "_grandpa_",
            "_lord_",
            "_m_",
        ],
    );
    let gt = match (nam, nu) {
        (true, false) => GioiTinh::Nam,
        (false, true) => GioiTinh::Nu,
        _ => GioiTinh::KhongRo,
    };
    let tuoi = if co_tu(
        &t,
        &[
            "_be_gai_",
            "_be_trai_",
            "_tre_em_",
            "_em_be_",
            "_nhi_",
            "_kid_",
            "_child_",
            "_boy_",
            "_girl_",
            "_little_",
            "_nho_",
        ],
    ) {
        Some(DoTuoi::TreEm)
    } else if co_tu(
        &t,
        &[
            "_gia_",
            "_lao_",
            "_cu_ong_",
            "_cu_ba_",
            "_ong_gia_",
            "_ba_gia_",
            "_old_",
            "_elder_",
            "_grandpa_",
            "_grandma_",
            "_ancient_",
            "_sage_",
        ],
    ) {
        Some(DoTuoi::Gia)
    } else if co_tu(
        &t,
        &[
            "_tre_",
            "_thanh_nien_",
            "_thieu_nu_",
            "_co_gai_",
            "_chang_trai_",
            "_teen_",
            "_young_",
            "_sinh_vien_",
        ],
    ) {
        Some(DoTuoi::Tre)
    } else if co_tu(&t, &["_trung_nien_", "_trung_", "_adult_", "_mid_"]) {
        Some(DoTuoi::TrungNien)
    } else {
        None
    };
    (gt, tuoi)
}

/// Phân loại một file giọng mẫu trong kho giọng dựa trên tên file + cao độ F0 đo được.
pub fn phan_loai_giong(file: &str, f0: Option<f64>) -> HoSoGiong {
    let stem = file.rsplit_once('.').map(|x| x.0).unwrap_or(file);
    let (mut gt, tuoi_ten) = doan_tu_ten(stem);
    if gt == GioiTinh::KhongRo {
        if let Some(hz) = f0 {
            if hz >= 175.0 {
                gt = GioiTinh::Nu;
            } else if hz <= 155.0 {
                gt = GioiTinh::Nam;
            }
        }
    }
    let do_tuoi = tuoi_ten.unwrap_or_else(|| match (gt, f0) {
        (_, Some(hz)) if hz >= 275.0 => DoTuoi::TreEm,
        (GioiTinh::Nu, Some(hz)) if hz >= 225.0 => DoTuoi::Tre,
        (GioiTinh::Nam, Some(hz)) if hz <= 105.0 => DoTuoi::Gia,
        (GioiTinh::Nam, Some(hz)) if hz >= 138.0 => DoTuoi::Tre,
        _ => DoTuoi::TrungNien,
    });
    HoSoGiong {
        file: file.to_string(),
        gioi_tinh: gt,
        do_tuoi,
        f0,
    }
}

/// Phân loại nhân vật game dựa trên tên nhóm/nhân vật + cao độ F0 giọng gốc đo được trong game.
pub fn phan_loai_nhan_vat(ten: &str, f0: Option<f64>) -> HoSoNhanVat {
    let (mut gt, tuoi_ten) = doan_tu_ten(ten);
    // Ưu tiên cao độ F0 giọng thật nếu rõ ràng (trừ khi tên đã ghi rất rõ)
    if let Some(hz) = f0 {
        if gt == GioiTinh::KhongRo {
            if hz >= 175.0 {
                gt = GioiTinh::Nu;
            } else if hz <= 155.0 {
                gt = GioiTinh::Nam;
            }
        }
    }
    let do_tuoi = tuoi_ten.unwrap_or_else(|| match (gt, f0) {
        (_, Some(hz)) if hz >= 280.0 => DoTuoi::TreEm,
        (GioiTinh::Nu, Some(hz)) if hz >= 225.0 => DoTuoi::Tre,
        (GioiTinh::Nam, Some(hz)) if hz <= 105.0 => DoTuoi::Gia,
        (GioiTinh::Nam, Some(hz)) if hz >= 138.0 => DoTuoi::Tre,
        _ => DoTuoi::TrungNien,
    });
    HoSoNhanVat {
        ten: ten.to_string(),
        gioi_tinh: gt,
        do_tuoi,
        f0,
    }
}

fn diem_tuoi(a: DoTuoi, b: DoTuoi) -> f64 {
    if a == b {
        return 300.0;
    }
    let idx = |t: DoTuoi| match t {
        DoTuoi::TreEm => 0i32,
        DoTuoi::Tre => 1,
        DoTuoi::TrungNien => 2,
        DoTuoi::Gia => 3,
    };
    match (idx(a) - idx(b)).abs() {
        1 => 120.0,
        2 => -80.0,
        _ => -260.0,
    }
}

/// Tự động gán giọng trong `kho` cho từng nhân vật trong `nhan_vat` theo giới tính, độ tuổi, cao độ F0
/// và ưu tiên chia đều để các nhân vật khác nhau ít bị trùng giọng.
pub fn chia_giong_tu_dong(
    kho: &[HoSoGiong],
    nhan_vat: &[HoSoNhanVat],
) -> BTreeMap<String, String> {
    let mut kq = BTreeMap::new();
    if kho.is_empty() {
        return kq;
    }
    let mut da_dung: HashMap<&str, usize> = HashMap::new();
    for nv in nhan_vat {
        let mut tot: Option<(&HoSoGiong, f64)> = None;
        for g in kho {
            let mut diem = 0.0;
            // Giới tính là quan trọng nhất
            diem += match (nv.gioi_tinh, g.gioi_tinh) {
                (GioiTinh::Nam, GioiTinh::Nam) | (GioiTinh::Nu, GioiTinh::Nu) => 1000.0,
                (GioiTinh::Nam, GioiTinh::Nu) | (GioiTinh::Nu, GioiTinh::Nam) => -1000.0,
                _ => 0.0,
            };
            // Độ tuổi
            diem += diem_tuoi(nv.do_tuoi, g.do_tuoi);
            // Gần cao độ F0 gốc
            if let (Some(f_nv), Some(f_g)) = (nv.f0, g.f0) {
                diem -= (f_nv - f_g).abs() * 1.5;
            }
            // Phạt trùng giọng để chia đều kho giọng
            let lan = *da_dung.get(g.file.as_str()).unwrap_or(&0);
            diem -= (lan as f64) * 55.0;

            if tot.is_none_or(|(_, d)| diem > d) {
                tot = Some((g, diem));
            }
        }
        if let Some((g, _)) = tot {
            *da_dung.entry(g.file.as_str()).or_default() += 1;
            kq.insert(nv.ten.clone(), g.file.clone());
        }
    }
    kq
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phan_loai_va_chia_dung_gioi_tinh_tuoi() {
        let kho = vec![
            phan_loai_giong("be_gai.wav", Some(290.0)),
            phan_loai_giong("be_trai.wav", Some(285.0)),
            phan_loai_giong("nu_tre_1.wav", Some(235.0)),
            phan_loai_giong("nu_trung_nien.wav", Some(195.0)),
            phan_loai_giong("nam_tram.wav", Some(115.0)),
            phan_loai_giong("ong_gia.wav", Some(98.0)),
        ];
        assert_eq!(kho[0].gioi_tinh, GioiTinh::Nu);
        assert_eq!(kho[0].do_tuoi, DoTuoi::TreEm);
        assert_eq!(kho[1].gioi_tinh, GioiTinh::Nam);
        assert_eq!(kho[1].do_tuoi, DoTuoi::TreEm);
        assert_eq!(kho[5].gioi_tinh, GioiTinh::Nam);
        assert_eq!(kho[5].do_tuoi, DoTuoi::Gia);

        let nv = vec![
            phan_loai_nhan_vat("elder_ford", Some(100.0)),
            phan_loai_nhan_vat("ace", Some(200.0)),
            phan_loai_nhan_vat("little_girl", Some(295.0)),
            phan_loai_nhan_vat("riggs", Some(120.0)),
        ];
        let kq = chia_giong_tu_dong(&kho, &nv);
        assert_eq!(kq["elder_ford"], "ong_gia.wav");
        assert_eq!(kq["ace"], "nu_trung_nien.wav");
        assert_eq!(kq["little_girl"], "be_gai.wav");
        assert_eq!(kq["riggs"], "nam_tram.wav");
    }
}
