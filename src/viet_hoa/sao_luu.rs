//! Gói sao lưu Việt hóa để chuyển sang máy khác: bản dịch (bộ nhớ dịch, mục lục, cấu hình game),
//! giọng riêng + phân bổ giọng, lồng tiếng đã làm xong. Máy mới nhập gói rồi chỉ cần bấm Cài /
//! nạp gói DMM, không phải dịch hay lồng tiếng lại.
//!
//! Bố cục trong zip: `ban_dich/...` → thư mục dữ liệu, `giong_rieng/...` → kho giọng riêng,
//! `long_tieng/...` → `DichGame_LongTieng`, `goi_dmm/...` → Desktop, `sao_luu.json` = kê khai.
//! Phần này không gọi gì riêng của Windows để kiểm thử được ở mọi máy.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub const TEN_KE_KHAI: &str = "sao_luu.json";
const LOAI: &str = "viet_hoa_sao_luu";
/// Đánh dấu thư mục `do_file\<game>_<md5>` đến từ máy khác: md5 tính theo đường dẫn game nên
/// trên máy mới phải đổi tên theo đường dẫn mới (xem `nhan_thu_muc_nhap`).
pub const DAU_NHAP: &str = ".tu_may_khac";
const GOI_DMM: [&str; 2] = ["LongTieng_NhanVat.zip", "LongTieng_DanThuong.zip"];
const FILE_DU_LIEU: [&str; 2] = ["kho_kien_thuc.json", "phien_am.json"];
/// File nhỏ hơn mức này thì so từng byte khi nhập; lớn hơn chỉ so kích thước.
const SO_BYTE_TOI_DA: u64 = 8 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Muc {
    BanDich,
    GiongRieng,
    LongTiengXong,
    LongTiengDo,
}

impl Muc {
    pub const TAT_CA: [Muc; 4] = [
        Muc::BanDich,
        Muc::GiongRieng,
        Muc::LongTiengXong,
        Muc::LongTiengDo,
    ];
    pub fn ma(self) -> &'static str {
        match self {
            Muc::BanDich => "ban_dich",
            Muc::GiongRieng => "giong_rieng",
            Muc::LongTiengXong => "long_tieng_xong",
            Muc::LongTiengDo => "long_tieng_do",
        }
    }
    pub fn ten(self) -> &'static str {
        match self {
            Muc::BanDich => "Bản dịch chữ (bộ nhớ dịch, mục lục, game đã thêm, kho kiến thức)",
            Muc::GiongRieng => "Giọng riêng + phân bổ giọng (giong_rieng, phan_bo.json)",
            Muc::LongTiengXong => {
                "Lồng tiếng đã xong (gói DMM LongTieng_*.zip, mp3 Tomb Raider, game khác)"
            }
            Muc::LongTiengDo => "File lồng dở của Crimson Desert (_wem) để lồng tiếp – rất nặng",
        }
    }
}

/// Các chỗ chứa dữ liệu trên một máy.
#[derive(Clone, Debug, Default)]
pub struct ChoChua {
    /// thư mục dữ liệu của app (chứa `viet_hoa_game`)
    pub du_lieu: PathBuf,
    /// các thư mục `DichGame_LongTieng`; khi nhập ghi vào cái đầu tiên
    pub cac_lv: Vec<PathBuf>,
    pub giong_rieng: PathBuf,
    pub desktop: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct KeKhai {
    pub loai: String,
    pub phien_ban: u32,
    /// bản app lúc sao lưu
    pub app: String,
    /// giây UNIX
    pub ngay: u64,
    pub muc: Vec<String>,
    pub so_file: usize,
    pub tong_byte: u64,
    /// dấu vân tay bản game lúc sao lưu (vd. "crimson_desert" → md5 0020\0.pamt)
    #[serde(default)]
    pub dau_game: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct KetQuaNhap {
    pub ghi: usize,
    pub giong_het: usize,
    /// file cũ khác nội dung, đã đổi tên thành `*.truoc_nhap`
    pub da_giu_cu: usize,
}

fn ten_zip(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Mọi file dưới `goc` → (đường dẫn thật, đường dẫn tương đối).
fn duyet(goc: &Path, mut f: impl FnMut(PathBuf, &Path)) {
    let mut cho = vec![goc.to_path_buf()];
    while let Some(d) = cho.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(kieu) = e.file_type() else { continue };
            let p = e.path();
            if kieu.is_dir() {
                cho.push(p);
            } else if kieu.is_file() {
                if let Ok(rel) = p.strip_prefix(goc) {
                    let rel = rel.to_path_buf();
                    f(p, &rel);
                }
            }
        }
    }
}

fn file_tam(p: &Path) -> bool {
    p.extension().is_some_and(|e| e == "tam")
}

/// Bản sao file gốc của game và danh sách đã ghi thuộc về máy cũ, không mang theo.
fn bo_khoi_ban_dich(rel: &Path) -> bool {
    let c: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    file_tam(rel)
        || c.last().is_some_and(|t| t == DAU_NHAP)
        || (c.first().is_some_and(|t| t == "do_file")
            && (c.get(2).is_some_and(|t| t == "sao_luu")
                || (c.len() == 3 && c[2] == "da_ghi.json")))
}

/// Các file của một mục: (đường dẫn thật, tên trong zip).
pub fn gom(cho: &ChoChua, muc: Muc) -> Vec<(PathBuf, String)> {
    let mut ds = Vec::new();
    match muc {
        Muc::BanDich => {
            duyet(&cho.du_lieu.join("viet_hoa_game"), |p, rel| {
                if !bo_khoi_ban_dich(rel) {
                    ds.push((p, format!("ban_dich/viet_hoa_game/{}", ten_zip(rel))));
                }
            });
            for t in FILE_DU_LIEU {
                let p = cho.du_lieu.join(t);
                if p.is_file() {
                    ds.push((p, format!("ban_dich/{t}")));
                }
            }
        }
        Muc::GiongRieng => duyet(&cho.giong_rieng, |p, rel| {
            if !file_tam(rel) {
                ds.push((p, format!("giong_rieng/{}", ten_zip(rel))));
            }
        }),
        Muc::LongTiengXong => {
            for lv in &cho.cac_lv {
                for tr in ["RotTR", "TR2013"] {
                    duyet(&lv.join(tr).join("mp3"), |p, rel| {
                        ds.push((p, format!("long_tieng/{tr}/mp3/{}", ten_zip(rel))));
                    });
                    let mau = lv.join(tr).join("ban_mau.txt");
                    if mau.is_file() {
                        ds.push((mau, format!("long_tieng/{tr}/ban_mau.txt")));
                    }
                }
                for e in std::fs::read_dir(lv.join("Chung"))
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    let g = e.file_name().to_string_lossy().into_owned();
                    duyet(&e.path().join("LongTieng"), |p, rel| {
                        ds.push((
                            p,
                            format!("long_tieng/Chung/{g}/LongTieng/{}", ten_zip(rel)),
                        ));
                    });
                }
            }
            for t in GOI_DMM {
                let p = cho.desktop.join(t);
                if p.is_file() {
                    ds.push((p, format!("goi_dmm/{t}")));
                }
            }
        }
        Muc::LongTiengDo => {
            for lv in &cho.cac_lv {
                for ph in ["A", "B"] {
                    for e in std::fs::read_dir(lv.join(ph))
                        .into_iter()
                        .flatten()
                        .flatten()
                    {
                        let t = e.file_name().to_string_lossy().into_owned();
                        if t.starts_with("_wem") && e.path().is_dir() {
                            duyet(&e.path(), |p, rel| {
                                if !file_tam(rel) {
                                    ds.push((p, format!("long_tieng/{ph}/{t}/{}", ten_zip(rel))));
                                }
                            });
                        }
                    }
                }
            }
        }
    }
    ds
}

/// (số file, tổng byte) của từng mục.
pub fn uoc_tinh(cho: &ChoChua) -> Vec<(Muc, usize, u64)> {
    Muc::TAT_CA
        .iter()
        .map(|&m| {
            let ds = gom(cho, m);
            let b = ds
                .iter()
                .filter_map(|(p, _)| std::fs::metadata(p).ok())
                .map(|m| m.len())
                .sum();
            (m, ds.len(), b)
        })
        .collect()
}

/// md5 của mục lục chữ tiếng Anh Crimson Desert (`0020\0.pamt`): đổi khi game cập nhật chữ.
pub fn dau_crimson_desert(thu_muc_game: &Path) -> Option<String> {
    let b = std::fs::read(thu_muc_game.join("0020").join("0.pamt")).ok()?;
    Some(format!("{:x}", md5::compute(b)))
}

fn nen_nen(ten: &str) -> bool {
    let t = ten.to_ascii_lowercase();
    [".json", ".txt", ".tsv", ".csv", ".srt"]
        .iter()
        .any(|d| t.ends_with(d))
}

/// Ghi gói sao lưu ra `ra`. `bao(xong, tong, việc)`. Bị dừng thì xóa file dở.
pub fn xuat(
    cho: &ChoChua,
    chon: &[Muc],
    app: &str,
    dau_game: BTreeMap<String, String>,
    ra: &Path,
    bao: &dyn Fn(usize, usize, &str),
    dung: &AtomicBool,
) -> Result<KeKhai> {
    let mut ds = Vec::new();
    let mut da = HashSet::new();
    for &m in chon {
        for (p, t) in gom(cho, m) {
            if da.insert(t.clone()) {
                ds.push((p, t));
            }
        }
    }
    if ds.is_empty() {
        bail!("chưa có gì để sao lưu trong các mục đã chọn");
    }
    let tam = ra.with_extension("zip.tam");
    let ket = (|| -> Result<KeKhai> {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&tam).context("tạo file sao lưu")?);
        let tong = ds.len();
        let mut tong_byte = 0u64;
        for (i, (p, t)) in ds.iter().enumerate() {
            if dung.load(Ordering::Relaxed) {
                bail!("đã dừng");
            }
            if i % 50 == 0 {
                bao(i, tong, t);
            }
            let mut f = std::fs::File::open(p).with_context(|| format!("mở {}", p.display()))?;
            let co = f.metadata()?.len();
            let tuy = zip::write::SimpleFileOptions::default()
                .compression_method(if nen_nen(t) {
                    zip::CompressionMethod::Deflated
                } else {
                    zip::CompressionMethod::Stored
                })
                .large_file(co >= u32::MAX as u64);
            z.start_file(t.as_str(), tuy)?;
            std::io::copy(&mut f, &mut z).with_context(|| format!("chép {}", p.display()))?;
            tong_byte += co;
        }
        let kk = KeKhai {
            loai: LOAI.into(),
            phien_ban: 1,
            app: app.into(),
            ngay: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            muc: chon.iter().map(|m| m.ma().to_string()).collect(),
            so_file: tong,
            tong_byte,
            dau_game,
        };
        z.start_file(
            TEN_KE_KHAI,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )?;
        z.write_all(&serde_json::to_vec_pretty(&kk)?)?;
        z.finish()?;
        Ok(kk)
    })();
    match ket {
        Ok(kk) => {
            std::fs::rename(&tam, ra).context("ghi file sao lưu")?;
            Ok(kk)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tam);
            Err(e)
        }
    }
}

/// Đọc kê khai của gói (để hỏi trước khi nhập).
pub fn doc_ke_khai(zip: &Path) -> Result<KeKhai> {
    let f = std::fs::File::open(zip).with_context(|| format!("mở {}", zip.display()))?;
    let mut z = zip::ZipArchive::new(f).context("file không phải zip hợp lệ")?;
    let mut e = z.by_name(TEN_KE_KHAI).map_err(|_| {
        anyhow::anyhow!("đây không phải gói sao lưu Việt hóa (thiếu {TEN_KE_KHAI})")
    })?;
    let mut s = String::new();
    e.read_to_string(&mut s)?;
    let kk: KeKhai = serde_json::from_str(&s).context("kê khai hỏng")?;
    if kk.loai != LOAI {
        bail!("đây không phải gói sao lưu Việt hóa");
    }
    Ok(kk)
}

/// Thư mục đích của một mục trong zip, hoặc None nếu không nhận.
fn dich_cua(cho: &ChoChua, ten: &Path) -> Option<PathBuf> {
    let mut c = ten.components();
    let dau = match c.next()? {
        Component::Normal(x) => x.to_string_lossy().into_owned(),
        _ => return None,
    };
    let con = c.as_path();
    if con.as_os_str().is_empty() {
        return None;
    }
    let goc = match dau.as_str() {
        "ban_dich" => cho.du_lieu.clone(),
        "giong_rieng" => cho.giong_rieng.clone(),
        "long_tieng" => cho.cac_lv.first()?.clone(),
        "goi_dmm" => cho.desktop.clone(),
        _ => return None,
    };
    Some(goc.join(con))
}

/// Giải gói vào máy này. File đang có mà khác nội dung thì giữ lại thành `*.truoc_nhap`.
pub fn nhap(
    zip: &Path,
    cho: &ChoChua,
    bao: &dyn Fn(usize, usize, &str),
    dung: &AtomicBool,
) -> Result<KetQuaNhap> {
    doc_ke_khai(zip)?;
    let f = std::fs::File::open(zip)?;
    let mut z = zip::ZipArchive::new(f)?;
    let can_lv = (0..z.len()).any(|i| {
        z.by_index(i)
            .ok()
            .and_then(|e| e.enclosed_name())
            .is_some_and(|p| p.starts_with("long_tieng"))
    });
    if can_lv && cho.cac_lv.is_empty() {
        bail!("không biết chỗ để file lồng tiếng (DichGame_LongTieng)");
    }
    let mut kq = KetQuaNhap::default();
    let mut do_file: BTreeSet<String> = BTreeSet::new();
    let tong = z.len();
    for i in 0..tong {
        if dung.load(Ordering::Relaxed) {
            bail!("đã dừng (các file đã nhập vẫn giữ)");
        }
        let mut e = z.by_index(i)?;
        if e.is_dir() {
            continue;
        }
        let Some(ten) = e.enclosed_name() else {
            continue;
        };
        let Some(dich) = dich_cua(cho, &ten) else {
            continue;
        };
        let ten_z = ten_zip(&ten);
        if i % 50 == 0 {
            bao(i, tong, &ten_z);
        }
        if let Some(rest) = ten_z.strip_prefix("ban_dich/viet_hoa_game/do_file/") {
            if let Some((g, _)) = rest.split_once('/') {
                do_file.insert(g.to_string());
            }
        }
        let co = e.size();
        let mut dem: Option<Vec<u8>> = None;
        if let Ok(m) = std::fs::metadata(&dich) {
            if m.len() == co {
                if co > SO_BYTE_TOI_DA {
                    kq.giong_het += 1;
                    continue;
                }
                let mut b = Vec::with_capacity(co as usize);
                e.read_to_end(&mut b)?;
                if std::fs::read(&dich).is_ok_and(|c| c == b) {
                    kq.giong_het += 1;
                    continue;
                }
                dem = Some(b);
            }
            let cu = PathBuf::from(format!("{}.truoc_nhap", dich.display()));
            let _ = std::fs::remove_file(&cu);
            std::fs::rename(&dich, &cu)
                .with_context(|| format!("giữ bản cũ {}", dich.display()))?;
            kq.da_giu_cu += 1;
        }
        if let Some(cha) = dich.parent() {
            std::fs::create_dir_all(cha)?;
        }
        let tam = PathBuf::from(format!("{}.tam", dich.display()));
        {
            let mut ra =
                std::fs::File::create(&tam).with_context(|| format!("ghi {}", dich.display()))?;
            match dem {
                Some(b) => ra.write_all(&b)?,
                None => {
                    std::io::copy(&mut e, &mut ra)?;
                }
            }
        }
        std::fs::rename(&tam, &dich)?;
        kq.ghi += 1;
    }
    let goc_do = cho.du_lieu.join("viet_hoa_game").join("do_file");
    for g in do_file {
        let _ = std::fs::write(goc_do.join(g).join(DAU_NHAP), b"");
    }
    Ok(kq)
}

/// `muc_tieu` = `do_file\<tên>_<md5 đường dẫn game>` chưa có: nếu đúng một thư mục cùng tên game
/// mang dấu nhập từ máy khác thì đổi tên nó thành `muc_tieu` (game nằm ở đường dẫn khác máy cũ).
pub fn nhan_thu_muc_nhap(muc_tieu: &Path) -> bool {
    if muc_tieu.exists() {
        return false;
    }
    let (Some(cha), Some(ten)) = (muc_tieu.parent(), muc_tieu.file_name()) else {
        return false;
    };
    let ten = ten.to_string_lossy();
    let Some(dau) = ten
        .len()
        .checked_sub(8)
        .filter(|&n| ten.is_char_boundary(n))
    else {
        return false;
    };
    let truoc = &ten[..dau];
    if !truoc.ends_with('_') {
        return false;
    }
    let ung: Vec<PathBuf> = std::fs::read_dir(cha)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let t = e.file_name().to_string_lossy().into_owned();
            t.len() == ten.len() && t.starts_with(truoc) && e.path().join(DAU_NHAP).is_file()
        })
        .map(|e| e.path())
        .collect();
    if ung.len() != 1 || std::fs::rename(&ung[0], muc_tieu).is_err() {
        return false;
    }
    let _ = std::fs::remove_file(muc_tieu.join(DAU_NHAP));
    true
}

#[cfg(test)]
mod test {
    use super::*;

    fn ghi(p: &Path, nd: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, nd).unwrap();
    }

    fn cho(goc: &Path) -> ChoChua {
        ChoChua {
            du_lieu: goc.join("du_lieu"),
            cac_lv: vec![goc.join("DichGame_LongTieng")],
            giong_rieng: goc.join("DichGame_LongTieng").join("giong_rieng"),
            desktop: goc.join("Desktop"),
        }
    }

    #[test]
    fn xuat_nhap_chuyen_may() {
        let cu = tempfile::tempdir().unwrap();
        let a = cho(cu.path());
        let vhg = a.du_lieu.join("viet_hoa_game");
        ghi(
            &vhg.join("crimson_desert/bo_nho_dich.json"),
            r#"{"Hello":"Xin chào"}"#,
        );
        ghi(&vhg.join("rottr/muc_luc_mul.json"), "{}");
        ghi(&vhg.join("do_file/Game_X_0123abcd/bo_nho_dich.json"), "{}");
        ghi(&vhg.join("do_file/Game_X_0123abcd/da_ghi.json"), "{}");
        ghi(
            &vhg.join("do_file/Game_X_0123abcd/sao_luu/data/a.txt"),
            "gốc",
        );
        ghi(&a.du_lieu.join("kho_kien_thuc.json"), "[]");
        ghi(&a.du_lieu.join("khoa_api.txt"), "bí mật");
        ghi(
            &a.giong_rieng.join("phan_bo.json"),
            r#"{"unique_damian":"nu_tre.wav"}"#,
        );
        ghi(&a.giong_rieng.join("nu_tre.wav"), "RIFF");
        let lv = &a.cac_lv[0];
        ghi(&lv.join("RotTR/mp3/1/a.mp3"), "mp3");
        ghi(&lv.join("RotTR/goc/x.mp3"), "không mang");
        ghi(&lv.join("Chung/Game_X/LongTieng/data/v.wav"), "wav");
        ghi(&lv.join("A/_wem_kliff/1.wem"), "wem");
        ghi(&a.desktop.join("LongTieng_NhanVat.zip"), "zip");

        let uoc = uoc_tinh(&a);
        assert_eq!(uoc[0].1, 4, "bản dịch: 3 file game + kho kiến thức");
        assert_eq!(uoc[2].1, 3);
        assert_eq!(uoc[3].1, 1);

        let goi = cu.path().join("VietHoa_SaoLuu.zip");
        let mut dau = BTreeMap::new();
        dau.insert("crimson_desert".to_string(), "abc".to_string());
        let kk = xuat(
            &a,
            &[Muc::BanDich, Muc::GiongRieng, Muc::LongTiengXong],
            "0.6.23",
            dau,
            &goi,
            &|_, _, _| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(kk.so_file, 9);
        let doc = doc_ke_khai(&goi).unwrap();
        assert_eq!(doc.app, "0.6.23");
        assert_eq!(doc.dau_game["crimson_desert"], "abc");

        let moi = tempfile::tempdir().unwrap();
        let b = cho(moi.path());
        ghi(&b.du_lieu.join("kho_kien_thuc.json"), "[1]");
        let kq = nhap(&goi, &b, &|_, _, _| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(kq.ghi, 9);
        assert_eq!(kq.da_giu_cu, 1);
        let vhg2 = b.du_lieu.join("viet_hoa_game");
        assert!(
            std::fs::read_to_string(vhg2.join("crimson_desert/bo_nho_dich.json"))
                .unwrap()
                .contains("Xin chào")
        );
        assert!(!vhg2.join("do_file/Game_X_0123abcd/da_ghi.json").exists());
        assert!(!vhg2.join("do_file/Game_X_0123abcd/sao_luu").exists());
        assert!(vhg2
            .join("do_file/Game_X_0123abcd")
            .join(DAU_NHAP)
            .is_file());
        assert!(!b.du_lieu.join("khoa_api.txt").exists());
        assert_eq!(
            std::fs::read_to_string(b.du_lieu.join("kho_kien_thuc.json.truoc_nhap")).unwrap(),
            "[1]"
        );
        assert!(b.giong_rieng.join("phan_bo.json").is_file());
        assert!(b.cac_lv[0].join("RotTR/mp3/1/a.mp3").is_file());
        assert!(!b.cac_lv[0].join("A/_wem_kliff/1.wem").exists());
        assert!(b.desktop.join("LongTieng_NhanVat.zip").is_file());

        // nhập lại lần nữa: không ghi gì
        let kq = nhap(&goi, &b, &|_, _, _| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((kq.ghi, kq.giong_het), (0, 9));

        // game ở đường dẫn khác → md5 khác → nhận thư mục nhập
        let dich = vhg2.join("do_file/Game_X_99999999");
        assert!(nhan_thu_muc_nhap(&dich));
        assert!(dich.join("bo_nho_dich.json").is_file());
        assert!(!dich.join(DAU_NHAP).exists());
        assert!(!nhan_thu_muc_nhap(&vhg2.join("do_file/Game_X_77777777")));
    }

    #[test]
    fn dung_thi_xoa_file_do() {
        let d = tempfile::tempdir().unwrap();
        let a = cho(d.path());
        ghi(
            &a.du_lieu
                .join("viet_hoa_game/crimson_desert/bo_nho_dich.json"),
            "{}",
        );
        let goi = d.path().join("g.zip");
        assert!(xuat(
            &a,
            &[Muc::BanDich],
            "x",
            BTreeMap::new(),
            &goi,
            &|_, _, _| {},
            &AtomicBool::new(true)
        )
        .is_err());
        assert!(!goi.exists() && !goi.with_extension("zip.tam").exists());
        assert!(xuat(
            &a,
            &[Muc::LongTiengDo],
            "x",
            BTreeMap::new(),
            &goi,
            &|_, _, _| {},
            &AtomicBool::new(false)
        )
        .is_err());
    }

    #[test]
    fn khong_phai_goi_sao_luu() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("khac.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        z.start_file("../../thoat.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"x").unwrap();
        z.finish().unwrap();
        assert!(doc_ke_khai(&p).is_err());
        assert!(nhap(&p, &cho(d.path()), &|_, _, _| {}, &AtomicBool::new(false)).is_err());
    }
}
