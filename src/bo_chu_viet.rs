//! Bộ chữ tiếng Việt vẽ sẵn cho game (24 bộ atlas PNG + BMFont + JSON + SDF, 13 font OFL, script ghép dấu).
//! Gói `assets/bo_chu_viet/bo-chu-viet.zip` KHÔNG nhúng vào exe (giữ exe nhỏ): mỗi bản phát hành đính kèm
//! gói này, app tải đúng bản của mình khi người dùng bấm "Tải", kiểm SHA-256 rồi giải nén vào
//! `du_lieu\bo_chu_viet`. Chưa phát hành thì nạp tay từ file zip.
//! App chỉ xuất bộ chữ ra thư mục người dùng chọn, không cài thẳng vào game nào.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{anyhow, bail, ensure, Context, Result};
use sha2::{Digest, Sha256};

use crate::duong_dan;

const GOI_SHA256_FILE: &str = include_str!("../assets/bo_chu_viet/bo-chu-viet.zip.sha256");
/// Kích thước gói (byte), khớp file trong repo (có test kiểm).
pub const GOI_KICH: u64 = 8_559_328;
const TEN_GOI: &str = "bo-chu-viet.zip";
const THU_VIEN: [&str; 4] = ["pillow", "fonttools", "numpy", "scipy"];

pub fn goi_sha256() -> &'static str {
    GOI_SHA256_FILE.trim()
}

/// Gói đính kèm bản phát hành đúng phiên bản app (gói và mã SHA luôn đi cùng một commit).
pub fn url_goi() -> String {
    format!(
        "https://github.com/Zinit-mid/Viet-hoa/releases/download/v{}/{TEN_GOI}",
        env!("CARGO_PKG_VERSION")
    )
}

pub fn thu_muc() -> PathBuf {
    duong_dan::du_lieu().join("bo_chu_viet")
}

/// Thư mục có đủ bộ chữ + script + hướng dẫn chưa.
pub fn da_co(goc: &Path) -> bool {
    goc.join("HUONG_DAN.md").is_file()
        && goc.join("bo_chu").is_dir()
        && goc.join("scripts").join("tao_bo_chu.py").is_file()
}

fn sha256_file(p: &Path) -> Result<String> {
    let mut f = fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Tải gói về `du_lieu`, kiểm SHA-256, giải nén vào `thu_muc()`. Tải dở thì lần sau tải tiếp.
pub fn tai(tien: &dyn Fn(u64, u64)) -> Result<()> {
    let du = duong_dan::du_lieu();
    fs::create_dir_all(&du)?;
    let part = du.join("bo-chu-viet.zip.part");
    crate::cap_nhat::download_resume(&url_goi(), &part, GOI_KICH, tien).map_err(|e| {
        anyhow!(
            "{e}\nNếu bản này chưa có gói trên GitHub, bấm \"Nạp từ file zip...\" và chọn bo-chu-viet.zip."
        )
    })?;
    if sha256_file(&part)? != goi_sha256() {
        let _ = fs::remove_file(&part);
        bail!("SHA-256 gói bộ chữ không khớp – đã xóa, bấm tải lại");
    }
    nap_zip(&part, &thu_muc())?;
    let _ = fs::remove_file(&part);
    Ok(())
}

/// Giải nén gói vào `dich` (thay bộ cũ). Nhận zip có thư mục gốc `bo-chu-viet/` hoặc không.
/// Bỏ qua mọi đường dẫn thoát ra ngoài thư mục đích.
pub fn nap_zip(zip: &Path, dich: &Path) -> Result<()> {
    let f = fs::File::open(zip).with_context(|| format!("mở {}", zip.display()))?;
    let mut z = zip::ZipArchive::new(f).context("file không phải zip hợp lệ")?;
    let tam = dich.with_extension("tam");
    let _ = fs::remove_dir_all(&tam);
    fs::create_dir_all(&tam)?;
    let co_goc = (0..z.len()).all(|i| {
        z.by_index(i)
            .ok()
            .and_then(|e| e.enclosed_name())
            .is_some_and(|p| p.starts_with("bo-chu-viet"))
    });
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        let Some(ten) = e.enclosed_name() else {
            continue;
        };
        let tuong_doi = if co_goc {
            ten.strip_prefix("bo-chu-viet")
                .map(Path::to_path_buf)
                .unwrap_or_default()
        } else {
            ten
        };
        if tuong_doi.as_os_str().is_empty() {
            continue;
        }
        let ra = tam.join(&tuong_doi);
        if e.is_dir() {
            fs::create_dir_all(&ra)?;
            continue;
        }
        if let Some(cha) = ra.parent() {
            fs::create_dir_all(cha)?;
        }
        let mut out = fs::File::create(&ra)?;
        std::io::copy(&mut e, &mut out)?;
    }
    if !da_co(&tam) {
        let _ = fs::remove_dir_all(&tam);
        bail!("zip không phải gói bộ chữ tiếng Việt (thiếu HUONG_DAN.md / bo_chu / scripts)");
    }
    if dich.exists() {
        fs::remove_dir_all(dich).context("không xóa được bộ chữ cũ (file đang mở?)")?;
    }
    fs::rename(&tam, dich)?;
    Ok(())
}

// ---------------- danh mục bộ chữ ----------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Loai {
    Bitmap,
    PhuDeVien,
    Sdf,
    GhepDau,
}

impl Loai {
    pub const TAT_CA: [Loai; 4] = [Loai::Bitmap, Loai::PhuDeVien, Loai::Sdf, Loai::GhepDau];

    fn thu_muc(self) -> &'static str {
        match self {
            Loai::Bitmap => "bitmap",
            Loai::PhuDeVien => "phu_de_vien",
            Loai::Sdf => "sdf",
            Loai::GhepDau => "ghep_dau",
        }
    }
    pub fn ten(self) -> &'static str {
        match self {
            Loai::Bitmap => "Chữ trắng (bitmap)",
            Loai::PhuDeVien => "Phụ đề có viền",
            Loai::Sdf => "SDF (phóng to vẫn nét)",
            Loai::GhepDau => "Mẫu ghép dấu",
        }
    }
    /// Dùng cho game nào + cách thay (ngắn, hiện trong app và ghi vào HUONG_DAN.txt khi xuất).
    pub fn dung_cho(self) -> &'static str {
        match self {
            Loai::Bitmap => "Game dùng font ảnh BMFont (.fnt + .png): Godot, libGDX, Cocos, Phaser, MonoGame, \
nhiều game Unity UGUI cũ. Chữ trắng nền trong suốt, game tự tô màu.\n\
Cách thay: đổi tên .fnt + .png trùng tên file gốc của game rồi chép đè vào gói mod (KHÔNG sửa file gốc). \
Game đọc BMFont XML thì dùng .xml.fnt đổi tên thành .fnt. Kiểm scaleW/scaleH và dòng page file= khớp tên ảnh. \
Game đọc .dds thì đổi PNG sang DDS bằng texconv đúng định dạng gốc (BC3/BC7/RGBA8).",
            Loai::PhuDeVien => "Phụ đề / chữ nổi trên nền sáng: chữ trắng viền đen vẽ sẵn (có bản thêm bóng). \
Dùng như bộ bitmap (BMFont .fnt + .png), hợp cho game không tự vẽ viền chữ.",
            Loai::Sdf => "Unity TextMeshPro hoặc engine có shader SDF: atlas SDF cỡ 64, độ lan 8 px, phóng to vẫn nét.\n\
Cách thay: UABEA → Export Dump TMP_FontAsset → thay m_FaceInfo, m_GlyphTable, m_CharacterTable, \
m_AtlasWidth/Height, m_AtlasPadding bằng kết quả công cụ \"Đổi sang Unity TMP\" (từ file .json của bộ này) → Import Dump; \
nạp PNG vào Texture2D atlas (Plugins → Edit texture). Dễ hơn: XUnity.AutoTranslator với OverrideFontTextMeshPro.",
            Loai::GhepDau => "Ví dụ font KHÔNG có chữ Việt (Cinzel) được ghép dấu từ Noto Serif Bold. \
Muốn giữ đúng nét chữ của game: dùng công cụ \"Ghép dấu vào chữ bitmap của game\" với file .fnt/.json của game.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BoChu {
    pub loai: Loai,
    pub ten: String,
    pub dir: PathBuf,
}

impl BoChu {
    pub fn anh_xem_thu(&self) -> PathBuf {
        self.dir.join(format!("{}_xem_thu.png", self.ten))
    }
}

/// Liệt kê các bộ chữ đã giải nén (theo loại, rồi tên).
pub fn liet_ke(goc: &Path) -> Vec<BoChu> {
    let mut ds = Vec::new();
    for loai in Loai::TAT_CA {
        let Ok(rd) = fs::read_dir(goc.join("bo_chu").join(loai.thu_muc())) else {
            continue;
        };
        for e in rd.flatten() {
            let dir = e.path();
            let ten = e.file_name().to_string_lossy().into_owned();
            if dir.join(format!("{ten}.png")).is_file() {
                ds.push(BoChu { loai, ten, dir });
            }
        }
    }
    ds.sort_by(|a, b| (a.loai, &a.ten).cmp(&(b.loai, &b.ten)));
    ds
}

/// Font TTF gốc (OFL) trong gói.
pub fn fonts_goc(goc: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(goc.join("fonts_goc"))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf")))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// File giấy phép OFL của họ font (`BeVietnamPro-Bold_32_vien` → `OFL_bevietnampro.txt`).
pub fn giay_phep_cho(goc: &Path, ten: &str) -> Option<PathBuf> {
    let ho = ten.split(['-', '_', '.']).next()?.to_lowercase();
    let p = goc
        .join("fonts_goc")
        .join("giay_phep")
        .join(format!("OFL_{ho}.txt"));
    p.is_file().then_some(p)
}

fn ghi_kem(goc: &Path, ten: &str, ra: &Path, huong_dan: &str) -> Result<()> {
    if let Some(gp) = giay_phep_cho(goc, ten) {
        fs::copy(&gp, ra.join(gp.file_name().unwrap_or_default()))?;
    }
    let hd = goc.join("HUONG_DAN.md");
    if hd.is_file() {
        fs::copy(&hd, ra.join("HUONG_DAN_DAY_DU.md"))?;
    }
    let txt = format!(
        "{huong_dan}\n\nLưu ý:\n- Không sửa file gốc của game; đặt vào gói mod để gỡ được bằng cách xóa.\n\
- Font giấy phép SIL OFL: được nhúng vào mod, giữ kèm file OFL_*.txt, không bán riêng font.\n\
- Hướng dẫn đầy đủ (Unity, Unreal, Crimson Desert, Tomb Raider...): HUONG_DAN_DAY_DU.md\n"
    )
    .replace('\n', "\r\n");
    fs::write(ra.join("HUONG_DAN.txt"), txt)?;
    Ok(())
}

/// Chép một bộ chữ ra `<thu_muc_ra>\<tên bộ>` kèm giấy phép + hướng dẫn ngắn. Trả về thư mục đã ghi.
pub fn xuat(goc: &Path, bo: &BoChu, thu_muc_ra: &Path) -> Result<PathBuf> {
    let ra = thu_muc_ra.join(&bo.ten);
    fs::create_dir_all(&ra)?;
    for e in fs::read_dir(&bo.dir)?.flatten() {
        let p = e.path();
        if p.is_file() && e.file_name() != "xong" {
            fs::copy(&p, ra.join(e.file_name()))?;
        }
    }
    ghi_kem(
        goc,
        &bo.ten,
        &ra,
        &format!(
            "Bộ chữ {} – {}\n\n{}",
            bo.ten,
            bo.loai.ten(),
            bo.loai.dung_cho()
        ),
    )?;
    Ok(ra)
}

/// Chép font TTF gốc ra `<thu_muc_ra>\<tên font>` kèm giấy phép.
pub fn xuat_font(goc: &Path, ttf: &Path, thu_muc_ra: &Path) -> Result<PathBuf> {
    let ten = ttf
        .file_stem()
        .ok_or_else(|| anyhow!("tên font lỗi"))?
        .to_string_lossy()
        .into_owned();
    let ra = thu_muc_ra.join(&ten);
    fs::create_dir_all(&ra)?;
    fs::copy(ttf, ra.join(ttf.file_name().unwrap_or_default()))?;
    ghi_kem(
        goc,
        &ten,
        &ra,
        &format!(
            "Font {ten} (TTF, đủ chữ Việt)\n\nGame đọc font TTF/OTF (Unity Font asset, Unreal .ufont, Crimson Desert...): \
thay font của game bằng file này, hoặc giữ nét game bằng công cụ \"Ghép dấu vào font TTF của game\" \
(lấy dấu từ font này)."
        ),
    )?;
    Ok(ra)
}

// ---------------- chạy script ----------------

#[derive(Clone, Debug, PartialEq)]
pub enum Viec {
    /// Ghép dấu Việt vào font TTF của game (giữ nét game).
    GhepTtf {
        font: PathBuf,
        donor: PathBuf,
        ep_hoa: f32,
        ra: PathBuf,
    },
    /// Ghép dấu vào atlas bitmap sẵn có của game (BMFont .fnt / .json).
    GhepBmfont {
        fnt: PathBuf,
        donor: PathBuf,
        vien: u32,
        ep_hoa: f32,
        ra: PathBuf,
    },
    /// Vẽ bộ chữ mới từ font có chữ Việt.
    TaoMoi {
        font: PathBuf,
        co: u32,
        bo_ky_tu: String,
        vien: u32,
        sdf: bool,
        ra: PathBuf,
    },
    /// Đổi JSON của bộ chữ sang bảng glyph Unity TextMeshPro.
    XuatTmp { json: PathBuf, ra: PathBuf },
}

fn so(x: impl ToString) -> OsString {
    OsString::from(x.to_string())
}

impl Viec {
    /// Đối số cho python: đường dẫn script rồi các tham số.
    pub fn doi_so(&self, scripts: &Path) -> Vec<OsString> {
        let (script, cap): (&str, Vec<(&str, OsString)>) = match self {
            Viec::GhepTtf {
                font,
                donor,
                ep_hoa,
                ra,
            } => (
                "ghep_ttf.py",
                vec![
                    ("--font", font.into()),
                    ("--donor", donor.into()),
                    ("--out", ra.into()),
                    ("--ep-hoa", so(format!("{ep_hoa:.2}"))),
                ],
            ),
            Viec::GhepBmfont {
                fnt,
                donor,
                vien,
                ep_hoa,
                ra,
            } => (
                "ghep_dau_bmfont.py",
                vec![
                    ("--fnt", fnt.into()),
                    ("--donor", donor.into()),
                    ("--out", ra.into()),
                    ("--vien", so(vien)),
                    ("--ep-hoa", so(format!("{ep_hoa:.2}"))),
                ],
            ),
            Viec::TaoMoi {
                font,
                co,
                bo_ky_tu,
                vien,
                sdf,
                ra,
            } => {
                let mut v = vec![
                    ("--font", font.into()),
                    ("--size", so(co)),
                    ("--charset", so(bo_ky_tu)),
                    ("--out", ra.into()),
                ];
                if *vien > 0 {
                    v.push(("--outline", so(vien)));
                }
                if *sdf {
                    v.push(("--sdf", so(8)));
                    v.push(("--max-width", so(2048)));
                }
                ("tao_bo_chu.py", v)
            }
            Viec::XuatTmp { json, ra } => (
                "xuat_tmp.py",
                vec![("--json", json.into()), ("--out", ra.into())],
            ),
        };
        let mut a = vec![scripts.join(script).into_os_string()];
        for (k, g) in cap {
            a.push(k.into());
            a.push(g);
        }
        a
    }

    /// Nơi kết quả nằm (để mở thư mục sau khi xong).
    pub fn ket_qua(&self) -> &Path {
        match self {
            Viec::GhepTtf { ra, .. }
            | Viec::GhepBmfont { ra, .. }
            | Viec::TaoMoi { ra, .. }
            | Viec::XuatTmp { ra, .. } => ra,
        }
    }
}

fn an(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .stdin(Stdio::null())
}

/// Cài pillow / fonttools / numpy / scipy vào Python riêng nếu thiếu, KHÔNG đổi bản nào đang có
/// (ràng buộc theo pip freeze, như khi cài onnxruntime).
fn bao_dam_thu_vien(py: &Path, bao: &dyn Fn(&str)) -> Result<()> {
    let co = an(Command::new(py).args(["-I", "-c", "import PIL, fontTools, numpy, scipy"]))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    if co {
        return Ok(());
    }
    bao("Lần đầu: đang cài thư viện vẽ chữ (pillow, fonttools, numpy, scipy)...");
    let o = an(Command::new(py).args(["-m", "pip", "freeze", "--disable-pip-version-check"]))
        .output()?;
    let rang_buoc: String = String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter(|d| d.contains("==") && !d.starts_with('-'))
        .map(|d| format!("{d}\n"))
        .collect();
    let rb = duong_dan::du_lieu().join("bo_chu_rang_buoc.txt");
    fs::write(&rb, rang_buoc)?;
    let o = an(Command::new(py)
        .args([
            "-m",
            "pip",
            "install",
            "--no-warn-script-location",
            "--disable-pip-version-check",
            "-c",
        ])
        .arg(&rb)
        .args(THU_VIEN))
    .output()?;
    let _ = fs::remove_file(&rb);
    if !o.status.success() {
        let loi = String::from_utf8_lossy(&o.stderr);
        let cuoi: Vec<&str> = loi.lines().rev().take(3).collect();
        bail!("không cài được thư viện vẽ chữ: {}", cuoi.join(" | "));
    }
    Ok(())
}

/// Chạy một công cụ bằng Python riêng của app. Trả về vài dòng cuối của script.
pub fn chay(goc: &Path, viec: &Viec, bao: &dyn Fn(&str)) -> Result<String> {
    let py = duong_dan::python()
        .ok_or_else(|| anyhow!("chưa có Python riêng – vào Cài đặt > Công cụ đi kèm để tải"))?;
    ensure!(da_co(goc), "chưa có bộ chữ – bấm Tải bộ chữ trước");
    bao_dam_thu_vien(&py, bao)?;
    match viec {
        Viec::TaoMoi { ra, .. } | Viec::GhepBmfont { ra, .. } => fs::create_dir_all(ra)?,
        Viec::GhepTtf { ra, .. } | Viec::XuatTmp { ra, .. } => {
            if let Some(cha) = ra.parent() {
                fs::create_dir_all(cha)?;
            }
        }
    }
    bao("Đang chạy...");
    let o = an(Command::new(&py)
        .arg("-I")
        .args(viec.doi_so(&goc.join("scripts")))
        .current_dir(goc))
    .output()?;
    let ra = String::from_utf8_lossy(&o.stdout).into_owned();
    let loi = String::from_utf8_lossy(&o.stderr).into_owned();
    if !o.status.success() {
        let cuoi: Vec<&str> = loi.lines().rev().take(4).collect::<Vec<_>>();
        bail!(
            "script lỗi: {}",
            cuoi.into_iter().rev().collect::<Vec<_>>().join("\n")
        );
    }
    Ok(ra
        .lines()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n"))
}

#[cfg(test)]
mod test {
    use super::*;
    use std::io::Write;

    fn goi_repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/bo_chu_viet/bo-chu-viet.zip")
    }

    #[test]
    fn goi_trong_repo_khop_sha_va_kich_thuoc() {
        let p = goi_repo();
        assert_eq!(fs::metadata(&p).unwrap().len(), GOI_KICH);
        assert_eq!(sha256_file(&p).unwrap(), goi_sha256());
        assert_eq!(goi_sha256().len(), 64);
    }

    #[test]
    fn url_dung_phien_ban_app() {
        assert!(url_goi().ends_with(&format!("/v{}/bo-chu-viet.zip", env!("CARGO_PKG_VERSION"))));
    }

    #[test]
    fn nap_goi_that_va_xuat() {
        let t = tempfile::tempdir().unwrap();
        let goc = t.path().join("bo_chu_viet");
        nap_zip(&goi_repo(), &goc).unwrap();
        assert!(da_co(&goc));
        let ds = liet_ke(&goc);
        assert_eq!(ds.len(), 24, "{ds:?}");
        for l in Loai::TAT_CA {
            assert!(ds.iter().any(|b| b.loai == l), "thiếu loại {l:?}");
        }
        assert!(ds.iter().all(|b| b.anh_xem_thu().is_file()));
        assert_eq!(fonts_goc(&goc).len(), 12);

        let bo = ds
            .iter()
            .find(|b| b.ten == "BeVietnamPro-Bold_32_vien")
            .unwrap();
        let ra = xuat(&goc, bo, &t.path().join("ra")).unwrap();
        for f in [
            "BeVietnamPro-Bold_32_vien.png",
            "BeVietnamPro-Bold_32_vien.fnt",
            "OFL_bevietnampro.txt",
            "HUONG_DAN.txt",
            "HUONG_DAN_DAY_DU.md",
        ] {
            assert!(ra.join(f).is_file(), "thiếu {f}");
        }
        assert!(!ra.join("xong").exists());
        let hd = fs::read_to_string(ra.join("HUONG_DAN.txt")).unwrap();
        assert!(hd.contains("BMFont"));

        let ttf = goc.join("fonts_goc/BarlowCondensed-Bold.ttf");
        let rf = xuat_font(&goc, &ttf, &t.path().join("ra")).unwrap();
        assert!(rf.join("BarlowCondensed-Bold.ttf").is_file());
        assert!(rf.join("OFL_barlowcondensed.txt").is_file());

        // nạp lại đè bộ cũ được
        nap_zip(&goi_repo(), &goc).unwrap();
        assert!(da_co(&goc));
        assert!(!goc.with_extension("tam").exists());
    }

    fn zip_tu(ds: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        let f = tempfile::NamedTempFile::new().unwrap();
        let mut w = zip::ZipWriter::new(f.reopen().unwrap());
        for (ten, nd) in ds {
            w.start_file(*ten, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(nd).unwrap();
        }
        w.finish().unwrap();
        f
    }

    #[test]
    fn zip_khong_dung_goi_thi_tu_choi_va_giu_bo_cu() {
        let t = tempfile::tempdir().unwrap();
        let goc = t.path().join("bc");
        fs::create_dir_all(goc.join("cu")).unwrap();
        let z = zip_tu(&[("a.txt", b"x")]);
        assert!(nap_zip(z.path(), &goc).is_err());
        assert!(goc.join("cu").is_dir());
        assert!(!goc.with_extension("tam").exists());
    }

    #[test]
    fn zip_khong_co_thu_muc_goc_va_duong_dan_thoat_ra_ngoai() {
        let t = tempfile::tempdir().unwrap();
        let goc = t.path().join("bc");
        let z = zip_tu(&[
            ("HUONG_DAN.md", b"hd"),
            ("bo_chu/bitmap/X-Bold_32/X-Bold_32.png", b"png"),
            ("scripts/tao_bo_chu.py", b"print()"),
            ("../thoat.txt", b"xau"),
        ]);
        nap_zip(z.path(), &goc).unwrap();
        assert!(da_co(&goc));
        assert!(!t.path().join("thoat.txt").exists());
        assert_eq!(liet_ke(&goc).len(), 1);
    }

    #[test]
    fn giay_phep_theo_ho_font() {
        let t = tempfile::tempdir().unwrap();
        let gp = t.path().join("fonts_goc/giay_phep");
        fs::create_dir_all(&gp).unwrap();
        fs::write(gp.join("OFL_notosans.txt"), "ofl").unwrap();
        assert!(giay_phep_cho(t.path(), "NotoSans-Bold_36_vien").is_some());
        assert!(giay_phep_cho(t.path(), "NotoSans-Regular.ttf").is_some());
        assert!(giay_phep_cho(t.path(), "Lora-Regular_32").is_none());
    }

    #[test]
    fn doi_so_script() {
        let s = Path::new("S");
        let v = Viec::TaoMoi {
            font: "f.ttf".into(),
            co: 40,
            bo_ky_tu: "day-du".into(),
            vien: 2,
            sdf: true,
            ra: "R".into(),
        }
        .doi_so(s);
        let v: Vec<String> = v.iter().map(|x| x.to_string_lossy().into()).collect();
        assert_eq!(v[0], Path::new("S").join("tao_bo_chu.py").to_string_lossy());
        assert_eq!(
            &v[1..],
            [
                "--font",
                "f.ttf",
                "--size",
                "40",
                "--charset",
                "day-du",
                "--out",
                "R",
                "--outline",
                "2",
                "--sdf",
                "8",
                "--max-width",
                "2048"
            ]
        );
        let v = Viec::GhepTtf {
            font: "g.ttf".into(),
            donor: "d.ttf".into(),
            ep_hoa: 0.8,
            ra: "o.ttf".into(),
        }
        .doi_so(s);
        let v: Vec<String> = v.iter().map(|x| x.to_string_lossy().into()).collect();
        assert!(v[0].ends_with("ghep_ttf.py"));
        assert_eq!(
            &v[1..],
            ["--font", "g.ttf", "--donor", "d.ttf", "--out", "o.ttf", "--ep-hoa", "0.80"]
        );
        let v = Viec::TaoMoi {
            font: "f.ttf".into(),
            co: 32,
            bo_ky_tu: "viet".into(),
            vien: 0,
            sdf: false,
            ra: "R".into(),
        }
        .doi_so(s);
        assert!(!v.iter().any(|x| x == "--outline" || x == "--sdf"));
    }
}
