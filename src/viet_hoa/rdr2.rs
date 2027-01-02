//! Việt hóa Red Dead Redemption 2 (Rockstar RAGE Engine, `.rpf` / `.yldb` + OpenRAGE CLI + Lenny's Mod Loader).

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::duong_dan;
use crate::viet_hoa::do_file::bo_dau;
use crate::viet_hoa::viec_dich::{khong_can_dich, BangTen, ViecDich};
use viet_hoa_core::rdr2::{
    doc_codewalker_xml, doc_oxt, duong_dan_lml_tu_vpath, ghi_codewalker_xml, ghi_oxt,
    kiem_tra_the_rdr2, kiem_tra_thu_muc, la_file_font_rdr2, la_tep_tieng_anh_rdr2,
    phan_loai_tep_yldb, tao_install_xml, tao_install_xml_day_du, KiemTraThuMucRdr2,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const URL_OPENRAGE: &str =
    "https://github.com/Two-Play/openRAGE/releases/download/v0.10.0/openrage-v0.10.0-windows-x86_64.zip";
const SHA256_OPENRAGE: &str =
    "39957144ac181b7408cb7085cf2b43dbbb616d0613253c3b016c67ce37d8e2d8";

const URL_ASI_LOADER: &str =
    "https://github.com/ThirteenAG/Ultimate-ASI-Loader/releases/download/v10.1.4/Ultimate-ASI-Loader-NoPDB_x64.zip";
const SHA256_ASI_LOADER: &str =
    "d16e0fccf13b92c07baf41ef5b3394a085a03027f07186a1fc44085c574ca461";

pub const URL_TRANG_LML: &str =
    "https://www.rdr2mods.com/downloads/rdr2/tools/76-lennys-mod-loader-rdr/";

const HUONG_DAN_RDR2: &str = "Bạn là dịch giả chuyên Việt hóa game Red Dead Redemption 2 (lấy bối cảnh miền Tây Hoa Kỳ năm 1899).
Bạn nhận một mảng JSON các chuỗi tiếng Anh và trả về mảng JSON các bản dịch tiếng Việt.

Quy tắc bắt buộc:
- CHỈ trả về một mảng JSON hợp lệ, CÙNG SỐ PHẦN TỬ, CÙNG THỨ TỰ. Không giải thích, không ```.
- GIỮ NGUYÊN tiếng Anh: tên nhân vật (Arthur Morgan, Dutch van der Linde, John Marston, Sadie Adler, Micah Bell, Hosea...), địa danh (Valentine, Saint Denis, Blackwater, Strawberry, Rhodes, Annesley, Guarma...), tên băng đảng, tên vũ khí/ngựa đặc trưng.
- Giữ NGUYÊN từng ký tự mọi thẻ mã của RAGE/RDR2: ~COLOR_...~, ~INPUT_...~, ~1~, ~a~, ~s~, ~n~, <...>, {...}, %s, %d, \\n.
- Văn phong tự nhiên, đậm chất cao bồi miền Tây cuối thế kỷ 19; xưng hô hợp vai (anh/chú/ông/tôi/tao/mày tùy ngữ cảnh băng đảng); menu và nút bấm ngắn gọn.";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MucRdr2 {
    pub tep: String,
    pub khoa: String,
    pub goc: String,
    #[serde(default = "uu_tien_mac_dinh")]
    pub uu_tien: u8,
}

fn uu_tien_mac_dinh() -> u8 {
    3
}

pub fn thu_muc_cong_cu() -> PathBuf {
    duong_dan::cong_cu().join("rdr2")
}

pub fn duong_openrage() -> PathBuf {
    thu_muc_cong_cu().join("openrage.exe")
}

pub fn co_openrage() -> bool {
    duong_openrage().is_file()
}

pub fn thu_muc_font() -> PathBuf {
    thu_muc_cong_cu().join("fonts")
}

pub fn so_file_font_san() -> usize {
    let mut ds = Vec::new();
    thu_thap_font(&thu_muc_font(), &mut ds);
    ds.len()
}

fn tai_va_kiem_sha256(url: &str, sha256_dung: &str, gioi_han: u64) -> Result<Vec<u8>> {
    let resp = ureq::get(url)
        .timeout(std::time::Duration::from_secs(300))
        .call()
        .with_context(|| format!("tải {url} thất bại"))?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(gioi_han)
        .read_to_end(&mut bytes)
        .context("đọc dữ liệu tải về")?;
    let mut h = Sha256::new();
    h.update(&bytes);
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hex != sha256_dung {
        bail!("SHA-256 không khớp ({hex})");
    }
    Ok(bytes)
}

/// Tải tự động OpenRAGE CLI v0.10.0 (`openrage.exe`) từ GitHub về `cong_cu\rdr2\`.
pub fn tai_openrage(bao: &dyn Fn(&str)) -> Result<PathBuf> {
    let dich = duong_openrage();
    if dich.is_file() {
        return Ok(dich);
    }
    bao("Đang tải OpenRAGE v0.10.0 (~57 MB) từ GitHub...");
    let bytes = tai_va_kiem_sha256(URL_OPENRAGE, SHA256_OPENRAGE, 200 << 20)?;
    bao("Đang giải nén openrage.exe...");
    let mut ar = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("mở zip OpenRAGE")?;
    let goc = thu_muc_cong_cu();
    std::fs::create_dir_all(&goc)?;
    let mut thay = false;
    for i in 0..ar.len() {
        let mut f = ar.by_index(i)?;
        let Some(rel) = f.enclosed_name() else {
            continue;
        };
        if f.is_dir() {
            continue;
        }
        let ten = rel
            .file_name()
            .map(|x| x.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if matches!(
            ten.as_str(),
            "openrage.exe" | "license" | "license-agpl-3.0" | "notice.md"
        ) {
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            let ten_goc = rel
                .file_name()
                .map(|x| x.to_string_lossy().into_owned())
                .unwrap_or(ten.clone());
            duong_dan::ghi_file(&goc.join(ten_goc), &buf)?;
            if ten == "openrage.exe" {
                thay = true;
            }
        }
    }
    if !thay {
        bail!("không thấy openrage.exe trong gói zip tải về");
    }
    Ok(dich)
}

const FONT_VIET_TTF: &[u8] = include_bytes!("../../assets/fonts/BeVietnamPro-Regular.ttf");

pub struct Rdr2Game {
    pub thu_muc: PathBuf,
    pub tm: PathBuf,
    pub kiem_tra: KiemTraThuMucRdr2,
    pub viec: ViecDich,
    pub muc_chu: Vec<MucRdr2>,
    /// Danh sách đường dẫn ảo `.awc` đã quét trong game (dùng cho lồng tiếng).
    pub awc_list: Vec<String>,
    /// 0 = Tất cả, 1 = Giao diện & Hệ thống, 2 = Cốt truyện chính, 3 = Thế giới mở
    pub uu_tien_loc: u8,
}

impl Rdr2Game {
    pub fn nap(thu_muc: &Path) -> Result<Self> {
        let kiem_tra = kiem_tra_thu_muc(thu_muc);
        if !kiem_tra.la_thu_muc_rdr2() {
            return Err(anyhow!(
                "Không thấy RDR2.exe hoặc file .rpf trong {}",
                thu_muc.display()
            ));
        }
        let tm = duong_dan::viet_hoa_game().join("rdr2");
        let _ = std::fs::create_dir_all(&tm);
        let mut viec = ViecDich::moi(tm.clone(), HUONG_DAN_RDR2, BangTen::default());
        viec.ten_game = "Red Dead Redemption 2".to_string();

        let muc_chu = doc_chu_trich(&tm.join("chu_trich_v2.json"));
        let awc_list: Vec<String> = std::fs::read(tm.join("awc_list.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Ok(Self {
            thu_muc: thu_muc.to_path_buf(),
            tm,
            kiem_tra,
            viec,
            muc_chu,
            awc_list,
            uu_tien_loc: 0,
        })
    }

    pub fn quet_lai(&mut self) {
        self.kiem_tra = kiem_tra_thu_muc(&self.thu_muc);
    }

    pub fn da_cai(&self) -> bool {
        self.thu_muc
            .join("lml")
            .join("VietHoa")
            .join("install.xml")
            .is_file()
    }

    /// Tải và cài tự động Ultimate ASI Loader v10.1.4 (`dinput8.dll`) vào thư mục game.
    pub fn tai_va_cai_asi_loader(&mut self, bao: &dyn Fn(&str)) -> Result<PathBuf> {
        bao("Đang tải Ultimate ASI Loader v10.1.4 (dinput8.dll) từ GitHub...");
        let bytes = tai_va_kiem_sha256(URL_ASI_LOADER, SHA256_ASI_LOADER, 20 << 20)?;
        let mut ar =
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("mở zip ASI Loader")?;
        let dich = self.thu_muc.join("dinput8.dll");
        let mut thay = false;
        for i in 0..ar.len() {
            let mut f = ar.by_index(i)?;
            let Some(rel) = f.enclosed_name() else {
                continue;
            };
            if rel
                .file_name()
                .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case("dinput8.dll"))
            {
                let mut buf = Vec::new();
                f.read_to_end(&mut buf)?;
                std::fs::write(&dich, &buf)
                    .with_context(|| format!("ghi {}", dich.display()))?;
                thay = true;
                break;
            }
        }
        if !thay {
            bail!("không thấy dinput8.dll trong gói zip tải về");
        }
        self.quet_lai();
        Ok(dich)
    }

    /// Nạp khóa giải mã RPF8 của RDR2 (từ file `RDR2.DMP` tạo bằng Task Manager hoặc `secrets.bin`)
    /// và lập danh mục tên file bằng `openrage rdr2-keys` + `openrage rdr2-names` (chỉ cần làm 1 lần).
    pub fn nap_khoa_rdr2(&mut self, tep: &Path, bao: &dyn Fn(&str)) -> Result<String> {
        let cli = tai_openrage(bao)?;
        let la_dump = tep
            .extension()
            .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("dmp"));
        bao(if la_dump {
            "Đang trích khóa giải mã RDR2 từ file memory dump (.DMP) – mất khoảng 1–2 phút..."
        } else {
            "Đang nạp khóa giải mã RDR2 từ file khóa..."
        });
        let mut cmd = Command::new(&cli);
        cmd.creation_flags(CREATE_NO_WINDOW).arg("rdr2-keys");
        if la_dump {
            cmd.arg("--dump").arg(tep);
        } else {
            cmd.arg("--file").arg(tep);
        }
        cmd.arg(&self.thu_muc);
        let out_keys = cmd
            .output()
            .map_err(|e| anyhow!("Không chạy được openrage.exe rdr2-keys: {e}"))?;
        if !out_keys.status.success() {
            let err = String::from_utf8_lossy(&out_keys.stderr);
            let out = String::from_utf8_lossy(&out_keys.stdout);
            bail!(
                "OpenRAGE nạp khóa RDR2 thất bại: {} {}",
                err.trim(),
                out.trim()
            );
        }
        let kq_khoa = String::from_utf8_lossy(&out_keys.stdout).trim().to_string();

        bao("Đang lập danh mục tên file trong các gói .rpf (chỉ làm lần đầu)...");
        let _ = Command::new(&cli)
            .creation_flags(CREATE_NO_WINDOW)
            .arg("rdr2-names")
            .arg(&self.thu_muc)
            .output();

        Ok(if kq_khoa.is_empty() {
            "Đã nạp khóa RDR2 thành công! Bây giờ hãy bấm \"Trích xuất chữ từ .rpf (OpenRAGE)\".".into()
        } else {
            format!("Đã nạp khóa RDR2 thành công ({kq_khoa}). Bây giờ hãy bấm \"Trích xuất chữ từ .rpf (OpenRAGE)\".")
        })
    }

    /// Trích xuất toàn bộ bảng chữ tiếng Anh `.yldb` từ các file `.rpf` bằng OpenRAGE CLI.
    pub fn trich_xuat_tu_rpf(&mut self, bao: &dyn Fn(&str)) -> Result<usize> {
        let cli = tai_openrage(bao)?;

        bao("Đang dò danh sách file chữ .yldb trong các gói .rpf...");
        let out_find = Command::new(&cli)
            .creation_flags(CREATE_NO_WINDOW)
            .args(["find", "*.yldb", "--use-game", "rdr2", "--game"])
            .arg(&self.thu_muc)
            .output()
            .map_err(|e| anyhow!("Không chạy được openrage.exe find: {e}"))?;
        if !out_find.status.success() {
            let err = String::from_utf8_lossy(&out_find.stderr);
            let low = err.to_lowercase();
            if low.contains("rdr2-keys") || low.contains("no rdr2 keys") || low.contains("keys") {
                bail!(
                    "Chưa có khóa giải mã RDR2. Hãy làm 1 lần duy nhất: mở game RDR2 tới menu chính → mở Task Manager → chuột phải RDR2.exe → Create memory dump file → bấm nút \"Nạp khóa RDR2 (.DMP / secrets.bin)...\" chọn file RDR2.DMP vừa tạo."
                );
            }
            bail!("OpenRAGE find *.yldb thất bại: {}", err.trim());
        }

        let stdout = String::from_utf8_lossy(&out_find.stdout);
        let mut vpaths: Vec<String> = stdout
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| la_tep_tieng_anh_rdr2(l))
            .collect();
        vpaths.sort();
        vpaths.dedup();
        if vpaths.is_empty() {
            bail!("Không tìm thấy file .yldb tiếng Anh nào trong các gói .rpf.");
        }

        let goc_oxt = self.tm.join("goc_oxt");
        if goc_oxt.exists() {
            let _ = std::fs::remove_dir_all(&goc_oxt);
        }
        std::fs::create_dir_all(&goc_oxt)?;

        let mut oxt_map: BTreeMap<String, String> = BTreeMap::new();
        let mut ds = Vec::new();
        let tong_tep = vpaths.len();

        for (idx, vpath) in vpaths.iter().enumerate() {
            let ten_oxt = format!("t_{idx:04}.oxt");
            let duong_oxt = goc_oxt.join(&ten_oxt);
            bao(&format!(
                "Đang trích ({}/{tong_tep}): {vpath}",
                idx + 1
            ));
            let out_txt = Command::new(&cli)
                .creation_flags(CREATE_NO_WINDOW)
                .arg("text")
                .arg(vpath)
                .args(["--use-game", "rdr2", "--game"])
                .arg(&self.thu_muc)
                .arg("-o")
                .arg(&duong_oxt)
                .output();
            if let Ok(r) = out_txt {
                if r.status.success() {
                    if let Ok(nd) = std::fs::read_to_string(&duong_oxt) {
                        let muc = doc_oxt(&nd, vpath);
                        let hop_le: Vec<MucRdr2> = muc
                            .into_iter()
                            .filter(|m| !khong_can_dich(&m.goc))
                            .map(|m| MucRdr2 {
                                tep: m.tep,
                                khoa: m.khoa,
                                goc: m.goc,
                                uu_tien: m.uu_tien as u8,
                            })
                            .collect();
                        if !hop_le.is_empty() {
                            oxt_map.insert(ten_oxt, vpath.clone());
                            ds.extend(hop_le);
                        }
                    }
                }
            }
        }

        duong_dan::ghi_file(&self.tm.join("oxt_map.json"), &serde_json::to_vec_pretty(&oxt_map)?)?;
        let so = ds.len();
        self.muc_chu = ds;
        luu_chu_trich(&self.tm.join("chu_trich_v2.json"), &self.muc_chu)?;
        Ok(so)
    }

    /// Nạp toàn bộ file `.oxt`, `.xml` và `.json` trong một thư mục.
    pub fn nap_thu_muc_chu(&mut self, thu_muc: &Path, bao: &dyn Fn(&str)) -> Result<usize> {
        let mut tep_ds = Vec::new();
        thu_thap_tep(thu_muc, &mut tep_ds);
        if tep_ds.is_empty() {
            bail!(
                "Không tìm thấy file .oxt, .xml hoặc .json nào trong {}",
                thu_muc.display()
            );
        }
        let goc_xml = self.tm.join("goc_xml");
        let _ = std::fs::create_dir_all(&goc_xml);

        let mut ds = Vec::new();
        for p in tep_ds {
            let tuong_doi = p
                .strip_prefix(thu_muc)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            bao(&format!("Đang đọc {tuong_doi}..."));
            if let Ok(muc) = doc_mot_tep(&p, &tuong_doi, Some(&goc_xml)) {
                ds.extend(muc);
            }
        }
        let so = ds.len();
        self.muc_chu = ds;
        luu_chu_trich(&self.tm.join("chu_trich_v2.json"), &self.muc_chu)?;
        Ok(so)
    }

    /// Nạp 1 file `.oxt`, `.xml` hoặc `.json` vào danh sách chữ RDR2.
    pub fn nap_tu_tep(&mut self, tep: &Path) -> Result<usize> {
        let ten = tep
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| "rdr2.json".into());
        let goc_xml = self.tm.join("goc_xml");
        let _ = std::fs::create_dir_all(&goc_xml);

        let ds = doc_mot_tep(tep, &ten, Some(&goc_xml))?;
        let so = ds.len();
        self.muc_chu = ds;
        luu_chu_trich(&self.tm.join("chu_trich_v2.json"), &self.muc_chu)?;
        Ok(so)
    }

    pub fn cau_can_dich(&self) -> Vec<String> {
        let mut da = HashSet::new();
        let mut out = Vec::new();
        for m in &self.muc_chu {
            if self.uu_tien_loc != 0 && m.uu_tien != self.uu_tien_loc {
                continue;
            }
            if !khong_can_dich(&m.goc) && da.insert(m.goc.clone()) {
                out.push(m.goc.clone());
            }
        }
        out
    }

    pub fn cau_chua_dich(&self) -> Vec<String> {
        let cau = self.cau_can_dich();
        self.viec.cau_can_dich(cau.iter().map(String::as_str))
    }

    pub fn thong_ke(&self) -> (usize, usize, usize, usize) {
        let cau = self.cau_can_dich();
        let chua = self.viec.cau_can_dich(cau.iter().map(|s| s.as_str()));
        let tong = cau.len();
        let con = chua.len();
        let da = tong.saturating_sub(con);
        let ky_con: usize = chua.iter().map(|s| s.chars().count()).sum();
        (tong, da, con, ky_con)
    }

    pub fn thong_ke_theo_muc(&self) -> [usize; 3] {
        let mut dem = [0usize; 3];
        for m in &self.muc_chu {
            let idx = (m.uu_tien.saturating_sub(1) as usize).min(2);
            dem[idx] += 1;
        }
        dem
    }

    /// Kiểm tra chất lượng bản dịch RDR2: phát hiện câu bị mất/sai thẻ `~...~` của RAGE.
    pub fn kiem_tra_qa(&self) -> (usize, usize, Vec<String>) {
        let bo_nho = self.viec.bo_nho.lock().unwrap();
        let cau = self.cau_can_dich();
        let mut da_dich = 0usize;
        let mut loi = 0usize;
        let mut mau = Vec::new();
        for goc in cau {
            if let Some(viet) = bo_nho.get(&goc) {
                da_dich += 1;
                if !kiem_tra_the_rdr2(&goc, viet) {
                    loi += 1;
                    if mau.len() < 5 {
                        mau.push(format!("Gốc: {goc} -> Dịch: {viet}"));
                    }
                }
            }
        }
        (da_dich, loi, mau)
    }

    pub fn xuat_csv(&self, tep: &Path) -> Result<usize> {
        let bo_nho = self.viec.bo_nho.lock().unwrap().clone();
        let mut wtr = csv::Writer::from_path(tep)?;
        wtr.write_record(["tep", "uu_tien", "khoa", "goc", "viet"])?;
        let mut n = 0usize;
        for m in &self.muc_chu {
            if self.uu_tien_loc != 0 && m.uu_tien != self.uu_tien_loc {
                continue;
            }
            let viet = bo_nho.get(&m.goc).map(|s| s.as_str()).unwrap_or("");
            wtr.write_record([
                m.tep.as_str(),
                &m.uu_tien.to_string(),
                m.khoa.as_str(),
                m.goc.as_str(),
                viet,
            ])?;
            n += 1;
        }
        wtr.flush()?;
        Ok(n)
    }

    pub fn nap_csv(&mut self, tep: &Path) -> Result<usize> {
        let mut rdr = csv::Reader::from_path(tep)?;
        let mut cap_nhat = BTreeMap::new();
        for rec in rdr.records() {
            let rec = rec?;
            let (Some(goc), Some(viet)) = (rec.get(3), rec.get(4)) else {
                continue;
            };
            let viet = viet.trim();
            if !goc.is_empty() && !viet.is_empty() {
                cap_nhat.insert(goc.to_string(), viet.to_string());
            }
        }
        let n = cap_nhat.len();
        if n > 0 {
            let mut b = self.viec.bo_nho.lock().unwrap();
            for (k, v) in cap_nhat {
                b.insert(k, v);
            }
            drop(b);
            self.viec.luu()?;
        }
        Ok(n)
    }

    /// Đóng gói bản dịch thành `.yldb` bằng OpenRAGE CLI và cài vào `<game>/lml/VietHoa/`.
    pub fn cai_vao_game(&mut self, khong_dau: bool, bao: &dyn Fn(&str)) -> Result<usize> {
        let bo_nho = self.viec.bo_nho.lock().unwrap().clone();
        let lml_goc = self.thu_muc.join("lml").join("VietHoa");
        let replace = lml_goc.join("replace");
        std::fs::create_dir_all(&replace)?;

        let mut so_tep_xuat = 0usize;
        let mut ds_yldb = Vec::new();

        // 1) Đóng gói các file .oxt đã trích từ OpenRAGE thành .yldb thật
        let oxt_map: BTreeMap<String, String> = std::fs::read(self.tm.join("oxt_map.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();

        if !oxt_map.is_empty() {
            let cli = tai_openrage(bao)?;
            let goc_oxt = self.tm.join("goc_oxt");
            let xuat_oxt = self.tm.join("xuat_oxt");
            std::fs::create_dir_all(&xuat_oxt)?;

            let tong = oxt_map.len();
            for (idx, (ten_oxt, vpath)) in oxt_map.iter().enumerate() {
                let Ok(oxt_goc) = std::fs::read_to_string(goc_oxt.join(ten_oxt)) else {
                    continue;
                };
                let (oxt_moi, da_thay) = if khong_dau {
                    ghi_oxt(&oxt_goc, &bo_nho, Some(&bo_dau))
                } else {
                    ghi_oxt(&oxt_goc, &bo_nho, None)
                };
                if da_thay == 0 {
                    continue;
                }
                let tep_oxt_moi = xuat_oxt.join(ten_oxt);
                duong_dan::ghi_file(&tep_oxt_moi, oxt_moi.as_bytes())?;

                let rel_lml = duong_dan_lml_tu_vpath(vpath);
                let dich_yldb = replace.join(&rel_lml);
                if let Some(cha) = dich_yldb.parent() {
                    std::fs::create_dir_all(cha)?;
                }
                bao(&format!(
                    "Đang đóng gói .yldb ({}/{tong}): {rel_lml} ({da_thay} câu)",
                    idx + 1
                ));
                let out = Command::new(&cli)
                    .creation_flags(CREATE_NO_WINDOW)
                    .arg("text")
                    .arg(vpath)
                    .args(["--use-game", "rdr2", "--game"])
                    .arg(&self.thu_muc)
                    .arg("--import")
                    .arg(&tep_oxt_moi)
                    .arg("-o")
                    .arg(&dich_yldb)
                    .output()
                    .map_err(|e| anyhow!("Không chạy được openrage.exe text --import: {e}"))?;
                if !out.status.success() {
                    let err = String::from_utf8_lossy(&out.stderr);
                    bail!("OpenRAGE đóng gói {rel_lml} lỗi: {}", err.trim());
                }
                ds_yldb.push(rel_lml);
                so_tep_xuat += 1;
            }
        }

        // 2) Nếu người dùng nạp file .xml CodeWalker thủ công
        let goc_xml = self.tm.join("goc_xml");
        let xuat_dich = self.tm.join("xuat_dich");
        let mut xml_files = Vec::new();
        thu_thap_tep(&goc_xml, &mut xml_files);
        for p in xml_files {
            if !p
                .extension()
                .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("xml"))
            {
                continue;
            }
            let Ok(xml_goc) = std::fs::read_to_string(&p) else {
                continue;
            };
            let tuong_doi = p
                .strip_prefix(&goc_xml)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let out_xml = if khong_dau {
                ghi_codewalker_xml(&xml_goc, &bo_nho, Some(&bo_dau))
            } else {
                ghi_codewalker_xml(&xml_goc, &bo_nho, None)
            };
            duong_dan::ghi_file(&xuat_dich.join(&tuong_doi), out_xml.as_bytes())?;
            so_tep_xuat += 1;
        }

        // 3) Chép font tiếng Việt nếu ở chế độ có dấu và người dùng có sẵn font trong cong_cu\rdr2\fonts\
        let mut ds_font = Vec::new();
        if !khong_dau {
            let font_dir = thu_muc_font();
            let mut font_files = Vec::new();
            thu_thap_font(&font_dir, &mut font_files);
            for fp in font_files {
                let rel = fp
                    .strip_prefix(&font_dir)
                    .unwrap_or(&fp)
                    .to_string_lossy()
                    .replace('\\', "/");
                let dich = replace.join(&rel);
                if let Some(cha) = dich.parent() {
                    std::fs::create_dir_all(cha)?;
                }
                std::fs::copy(&fp, &dich)?;
                ds_font.push(rel);
            }
        }

        let _ = (&ds_yldb, &ds_font);
        self.cap_nhat_install_xml()?;
        self.quet_lai();
        Ok(so_tep_xuat)
    }

    /// Sinh lại `lml/VietHoa/install.xml` từ toàn bộ file hiện có trong `lml/VietHoa/replace/`
    /// (giữ đồng bộ cả chữ `.yldb`, font `.gfx` và âm thanh lồng tiếng `.awc`).
    pub fn cap_nhat_install_xml(&self) -> Result<usize> {
        let lml_goc = self.thu_muc.join("lml").join("VietHoa");
        let replace = lml_goc.join("replace");
        std::fs::create_dir_all(&replace)?;
        let mut tat_ca = Vec::new();
        thu_thap_moi_tep(&replace, &replace, &mut tat_ca);
        tat_ca.sort();
        let xml_lml = tao_install_xml_day_du("Viet Hoa Red Dead Redemption 2", &tat_ca, &[]);
        duong_dan::ghi_file(&lml_goc.join("install.xml"), xml_lml.as_bytes())?;
        Ok(tat_ca.len())
    }

    /// Tự động trích các file font Scaleform (`.gfx`) từ `.rpf` của RDR2, chèn đầy đủ 134 chữ tiếng Việt
    /// có dấu (giữ nguyên nét chữ gốc của game qua `font_viet::them_tieng_viet`) và lưu vào `cong_cu\rdr2\fonts\`.
    pub fn tao_font_viet_tu_game(&mut self, bao: &dyn Fn(&str)) -> Result<(usize, usize)> {
        let cli = tai_openrage(bao)?;
        bao("Đang dò các file font Scaleform (.gfx) trong RDR2...");
        let out_find = Command::new(&cli)
            .creation_flags(CREATE_NO_WINDOW)
            .args(["find", "*font*.gfx", "--use-game", "rdr2", "--game"])
            .arg(&self.thu_muc)
            .output()
            .map_err(|e| anyhow!("Không chạy được openrage.exe find *font*.gfx: {e}"))?;
        if !out_find.status.success() {
            let err = String::from_utf8_lossy(&out_find.stderr);
            bail!("OpenRAGE find *font*.gfx thất bại: {}", err.trim());
        }
        let mut vpaths: Vec<String> = String::from_utf8_lossy(&out_find.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| l.to_lowercase().ends_with(".gfx"))
            .collect();
        vpaths.sort();
        vpaths.dedup();
        if vpaths.is_empty() {
            bail!("Không tìm thấy file *font*.gfx nào trong các gói .rpf (hãy chắc chắn đã nạp khóa RDR2 ở bước 1).");
        }

        let tam = self.tm.join("font_tam");
        let font_ra = thu_muc_font();
        std::fs::create_dir_all(&font_ra)?;

        let mut so_tep = 0usize;
        let mut tong_chu = 0usize;
        let tong = vpaths.len();

        for (idx, vpath) in vpaths.iter().enumerate() {
            if tam.exists() {
                let _ = std::fs::remove_dir_all(&tam);
            }
            std::fs::create_dir_all(&tam)?;
            let rel_lml = duong_dan_lml_tu_vpath(vpath);
            bao(&format!("Đang xử lý font ({}/{tong}): {rel_lml}", idx + 1));

            // 1) Trích xuất file .gfx gốc
            let mut bytes_opt: Option<Vec<u8>> = None;
            let out_ext = Command::new(&cli)
                .creation_flags(CREATE_NO_WINDOW)
                .arg("extract")
                .arg(vpath)
                .args(["--use-game", "rdr2", "--game"])
                .arg(&self.thu_muc)
                .arg("-o")
                .arg(&tam)
                .output();
            if let Ok(r) = out_ext {
                if r.status.success() {
                    if let Some(p) = tim_tep_dau_tien(&tam, "gfx") {
                        if let Ok(b) = std::fs::read(&p) {
                            if crate::viet_hoa::font_viet::co_font_latin(&b) {
                                bytes_opt = Some(b);
                            }
                        }
                    }
                }
            }

            // 2) Dự phòng: trích sang .swf bằng `openrage media --swf` nếu .gfx gốc bọc header RSC
            if bytes_opt.is_none() {
                let swf_p = tam.join("font.swf");
                let out_swf = Command::new(&cli)
                    .creation_flags(CREATE_NO_WINDOW)
                    .arg("media")
                    .arg(vpath)
                    .args(["--use-game", "rdr2", "--game"])
                    .arg(&self.thu_muc)
                    .arg("--swf")
                    .arg(&swf_p)
                    .output();
                if let Ok(r) = out_swf {
                    if r.status.success() {
                        if let Ok(b) = std::fs::read(&swf_p) {
                            if crate::viet_hoa::font_viet::co_font_latin(&b) {
                                bytes_opt = Some(b);
                            }
                        }
                    }
                }
            }

            let Some(gfx_goc) = bytes_opt else {
                continue;
            };
            match crate::viet_hoa::font_viet::them_tieng_viet(&gfx_goc, FONT_VIET_TTF) {
                Ok((gfx_moi, so)) if so > 0 => {
                    let dich = font_ra.join(&rel_lml);
                    duong_dan::ghi_file(&dich, &gfx_moi)?;
                    so_tep += 1;
                    tong_chu += so;
                }
                _ => {}
            }
        }

        if tam.exists() {
            let _ = std::fs::remove_dir_all(&tam);
        }
        if so_tep == 0 {
            bail!("Không có file font .gfx nào chứa bảng chữ Latin DefineFont3 để thêm dấu tiếng Việt.");
        }
        Ok((so_tep, tong_chu))
    }

    /// Quét toàn bộ file âm thanh `.awc` trong các gói `.rpf` của RDR2 (lưu vào `awc_list.json`).
    pub fn quet_am_thanh_awc(&mut self, bao: &dyn Fn(&str)) -> Result<usize> {
        let cli = tai_openrage(bao)?;
        bao("Đang quét danh sách gói âm thanh .awc trong RDR2...");
        let out = Command::new(&cli)
            .creation_flags(CREATE_NO_WINDOW)
            .args(["find", "*.awc", "--use-game", "rdr2", "--game"])
            .arg(&self.thu_muc)
            .output()
            .map_err(|e| anyhow!("Không chạy được openrage.exe find *.awc: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            bail!("OpenRAGE find *.awc thất bại: {}", err.trim());
        }
        let mut ds: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| l.to_lowercase().ends_with(".awc"))
            .collect();
        ds.sort();
        ds.dedup();
        self.awc_list = ds;
        duong_dan::ghi_file(
            &self.tm.join("awc_list.json"),
            &serde_json::to_vec_pretty(&self.awc_list)?,
        )?;
        Ok(self.awc_list.len())
    }

    /// Xuất danh sách `.awc` thoại và clip âm thanh bên trong ra CSV mẫu (`awc_vpath,clip_name,viet_text`)
    /// để người dùng điền lời thoại tiếng Việt cần lồng tiếng.
    pub fn xuat_csv_am_thanh_mau(&self, tep: &Path, bao: &dyn Fn(&str)) -> Result<usize> {
        if self.awc_list.is_empty() {
            bail!("Chưa quét danh sách .awc – hãy bấm \"Quét gói âm thanh (.awc)\" trước.");
        }
        let cli = tai_openrage(bao)?;
        let mut wtr = csv::Writer::from_path(tep)?;
        wtr.write_record(["awc_vpath", "clip_name", "viet_text"])?;

        // Ưu tiên các gói speech/dialogue/script/ped trước (giới hạn 40 gói đầu để xuất nhanh)
        let mut uu_tien: Vec<&String> = self
            .awc_list
            .iter()
            .filter(|p| {
                let l = p.to_lowercase();
                l.contains("speech")
                    || l.contains("dialogue")
                    || l.contains("script")
                    || l.contains("ped")
                    || l.contains("vo_")
            })
            .collect();
        if uu_tien.is_empty() {
            uu_tien = self.awc_list.iter().collect();
        }
        let gioi_han = uu_tien.len().min(40);
        let mut dong = 0usize;

        for (idx, vpath) in uu_tien.into_iter().take(gioi_han).enumerate() {
            bao(&format!("Đang đọc danh sách clip ({}/{gioi_han}): {vpath}", idx + 1));
            let out = Command::new(&cli)
                .creation_flags(CREATE_NO_WINDOW)
                .arg("audio")
                .arg(vpath)
                .args(["--use-game", "rdr2", "--game"])
                .arg(&self.thu_muc)
                .output();
            let Ok(r) = out else { continue };
            if !r.status.success() {
                continue;
            }
            for line in String::from_utf8_lossy(&r.stdout).lines() {
                let t = line.trim();
                if t.is_empty()
                    || t.starts_with("Bank")
                    || t.starts_with("Stream")
                    || t.starts_with("Name")
                    || t.starts_with('-')
                {
                    continue;
                }
                if let Some(ten_clip) = t.split_whitespace().next() {
                    let clip_sach = ten_clip.trim_end_matches(".wav");
                    if !clip_sach.is_empty() {
                        wtr.write_record([vpath.as_str(), clip_sach, ""])?;
                        dong += 1;
                    }
                }
            }
        }
        wtr.flush()?;
        Ok(dong)
    }

    /// Lồng tiếng RDR2 từ bảng CSV (`awc_vpath,clip_name,viet_text`) bằng VieNeu TTS + đóng gói `.awc` vào LML.
    pub fn long_tieng_bang_csv(
        &mut self,
        tep_csv: &Path,
        giong_mau: &Path,
        bao: &dyn Fn(&str),
    ) -> Result<(usize, usize)> {
        let _khoa_ai = crate::ai_local::KhoaLongTieng::vao()?;
        let cli = tai_openrage(bao)?;

        let mut rdr = csv::Reader::from_path(tep_csv)?;
        let mut theo_awc: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for rec in rdr.records() {
            let rec = rec?;
            let (Some(vpath), Some(clip), Some(viet)) = (rec.get(0), rec.get(1), rec.get(2)) else {
                continue;
            };
            let (vpath, clip, viet) = (vpath.trim(), clip.trim(), viet.trim());
            if !vpath.is_empty() && !clip.is_empty() && !viet.is_empty() {
                theo_awc
                    .entry(vpath.to_string())
                    .or_default()
                    .push((clip.to_string(), viet.to_string()));
            }
        }
        if theo_awc.is_empty() {
            bail!("File CSV chưa có dòng nào điền cột viet_text.");
        }

        let wav_dir = self.tm.join("long_tieng_wav");
        std::fs::create_dir_all(&wav_dir)?;

        let mut ds_tts: Vec<(String, String, f64)> = Vec::new();
        let mut id_map: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut stt = 0usize;
        for (vpath, clips) in &theo_awc {
            for (clip, viet) in clips {
                let id = format!("rdr2_{stt:05}");
                stt += 1;
                ds_tts.push((id.clone(), viet.clone(), 0.0));
                id_map.insert(id, (vpath.clone(), clip.clone()));
            }
        }

        bao(&format!("Đang tổng hợp giọng VieNeu cho {} câu thoại RDR2...", ds_tts.len()));
        let nhom = vec![crate::viet_hoa::giong_vieneu::Nhom {
            ten: "rdr2".into(),
            mau: giong_mau.to_path_buf(),
            ra: wav_dir.clone(),
            rms: 0.08,
            ds: ds_tts,
        }];
        let xong = crate::viet_hoa::giong_vieneu::chay(
            &nhom,
            &self.tm,
            0.0,
            &self.viec.dung,
            &|da, tong, ghi| bao(&format!("VieNeu {da}/{tong}: {ghi}")),
        )?;
        if !xong {
            bail!("Đã dừng giữa chừng khi tổng hợp giọng VieNeu.");
        }

        let lml_replace = self.thu_muc.join("lml").join("VietHoa").join("replace");
        let tam_rep = self.tm.join("awc_rep");
        let mut so_awc = 0usize;
        let mut so_clip = 0usize;

        for (vpath, clips) in &theo_awc {
            if tam_rep.exists() {
                let _ = std::fs::remove_dir_all(&tam_rep);
            }
            std::fs::create_dir_all(&tam_rep)?;
            let mut wavs_thay = Vec::new();
            for (id, (vp, clip_ten)) in &id_map {
                if vp != vpath {
                    continue;
                }
                let nguon_wav = wav_dir.join(format!("{id}.wav"));
                if nguon_wav.is_file() {
                    let dich_wav = tam_rep.join(format!("{clip_ten}.wav"));
                    std::fs::copy(&nguon_wav, &dich_wav)?;
                    wavs_thay.push(dich_wav);
                }
            }
            if wavs_thay.is_empty() {
                continue;
            }
            let rel_lml = duong_dan_lml_tu_vpath(vpath);
            let dich_awc = lml_replace.join(&rel_lml);
            if let Some(cha) = dich_awc.parent() {
                std::fs::create_dir_all(cha)?;
            }
            bao(&format!(
                "Đang đóng gói âm thanh vào {rel_lml} ({} clip)...",
                wavs_thay.len()
            ));
            let mut cmd = Command::new(&cli);
            cmd.creation_flags(CREATE_NO_WINDOW)
                .arg("audio")
                .arg(vpath)
                .args(["--use-game", "rdr2", "--game"])
                .arg(&self.thu_muc);
            for w in &wavs_thay {
                cmd.arg("--replace").arg(w);
            }
            cmd.arg("--save").arg(&dich_awc);
            let out = cmd
                .output()
                .map_err(|e| anyhow!("Không chạy được openrage.exe audio --replace: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                bail!(
                    "OpenRAGE đóng gói {rel_lml} lỗi (lưu ý RDR2 chỉ hỗ trợ thay gói bank, chưa hỗ trợ stream nhạc/cutscene): {}",
                    err.trim()
                );
            }
            so_awc += 1;
            so_clip += clips.len().min(wavs_thay.len());
        }

        self.cap_nhat_install_xml()?;
        self.quet_lai();
        Ok((so_awc, so_clip))
    }

    /// Cài Lenny's Mod Loader hoặc ScriptHookRDR2 / ASI Loader từ file `.zip` người dùng chọn vào thư mục game.
    pub fn cai_lml_tu_zip(&mut self, tep_zip: &Path, bao: &dyn Fn(&str)) -> Result<usize> {
        let f = std::fs::File::open(tep_zip).context("mở file zip LML / ASI Loader")?;
        let mut ar = zip::ZipArchive::new(f).context("file không phải zip hợp lệ")?;
        let mut da_giai = 0usize;
        for i in 0..ar.len() {
            let mut entry = ar.by_index(i)?;
            let Some(rel) = entry.enclosed_name() else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let low = rel_str.to_lowercase();
            let cat = if low.starts_with("modloader/") {
                PathBuf::from(&rel_str[10..])
            } else if low.starts_with("modmanager/") {
                continue;
            } else if low.starts_with("bin/") {
                PathBuf::from(&rel_str[4..])
            } else {
                rel.to_path_buf()
            };
            if cat.as_os_str().is_empty() {
                continue;
            }
            let dich = self.thu_muc.join(&cat);
            if let Some(cha) = dich.parent() {
                std::fs::create_dir_all(cha)?;
            }
            bao(&format!("Đang giải nén {}...", cat.display()));
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            std::fs::write(&dich, &buf).with_context(|| format!("ghi {}", dich.display()))?;
            da_giai += 1;
        }
        if da_giai == 0 {
            bail!("không có file phù hợp trong gói zip");
        }
        self.quet_lai();
        Ok(da_giai)
    }

    pub fn tao_khung_lml(&mut self) -> Result<PathBuf> {
        let goc = self.thu_muc.join("lml").join("VietHoa");
        let replace = goc.join("replace").join("x64").join("data").join("lang");
        std::fs::create_dir_all(&replace)?;
        let xml = tao_install_xml("Viet Hoa Red Dead Redemption 2", &[]);
        duong_dan::ghi_file(&goc.join("install.xml"), xml.as_bytes())?;
        self.quet_lai();
        Ok(goc)
    }

    pub fn go_lml(&mut self) -> Result<()> {
        let goc = self.thu_muc.join("lml").join("VietHoa");
        if goc.exists() {
            std::fs::remove_dir_all(&goc)?;
        }
        self.quet_lai();
        Ok(())
    }
}

fn thu_thap_font(dir: &Path, ra: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            thu_thap_font(&p, ra);
        } else if let Some(ten) = p.file_name().and_then(|x| x.to_str()) {
            if la_file_font_rdr2(ten) {
                ra.push(p);
            }
        }
    }
}

fn thu_thap_tep(dir: &Path, ra: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            thu_thap_tep(&p, ra);
        } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
            if ext.eq_ignore_ascii_case("oxt")
                || ext.eq_ignore_ascii_case("xml")
                || ext.eq_ignore_ascii_case("json")
            {
                ra.push(p);
            }
        }
    }
}

fn doc_mot_tep(p: &Path, ten_tep: &str, luu_xml_goc: Option<&Path>) -> Result<Vec<MucRdr2>> {
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let uu_tien = phan_loai_tep_yldb(ten_tep) as u8;

    if ext == "oxt" {
        let oxt = std::fs::read_to_string(p)?;
        let muc = doc_oxt(&oxt, ten_tep)
            .into_iter()
            .filter(|m| !khong_can_dich(&m.goc))
            .map(|m| MucRdr2 {
                tep: m.tep,
                khoa: m.khoa,
                goc: m.goc,
                uu_tien: m.uu_tien as u8,
            })
            .collect();
        return Ok(muc);
    }

    if ext == "xml" {
        let xml = std::fs::read_to_string(p)?;
        if let Some(goc_dir) = luu_xml_goc {
            let dich = goc_dir.join(ten_tep);
            let _ = duong_dan::ghi_file(&dich, xml.as_bytes());
        }
        let muc = doc_codewalker_xml(&xml, ten_tep)
            .into_iter()
            .filter(|m| !khong_can_dich(&m.goc))
            .map(|m| MucRdr2 {
                tep: m.tep,
                khoa: m.khoa,
                goc: m.goc,
                uu_tien: m.uu_tien as u8,
            })
            .collect();
        return Ok(muc);
    }

    let bytes = std::fs::read(p)?;
    let v: Value =
        serde_json::from_slice(&bytes).map_err(|e| anyhow!("File JSON không hợp lệ: {e}"))?;
    let mut ds = Vec::new();
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                if let Some(s) = val.as_str() {
                    if !khong_can_dich(s) {
                        ds.push(MucRdr2 {
                            tep: ten_tep.to_string(),
                            khoa: k,
                            goc: s.to_string(),
                            uu_tien,
                        });
                    }
                }
            }
        }
        Value::Array(a) => {
            for (idx, item) in a.into_iter().enumerate() {
                if let Some(s) = item.as_str() {
                    if !khong_can_dich(s) {
                        ds.push(MucRdr2 {
                            tep: ten_tep.to_string(),
                            khoa: idx.to_string(),
                            goc: s.to_string(),
                            uu_tien,
                        });
                    }
                } else if let Some(obj) = item.as_object() {
                    let k = obj
                        .get("key")
                        .or_else(|| obj.get("hash"))
                        .and_then(|x| x.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| idx.to_string());
                    if let Some(s) = obj
                        .get("text")
                        .or_else(|| obj.get("en"))
                        .or_else(|| obj.get("value"))
                        .and_then(|x| x.as_str())
                    {
                        if !khong_can_dich(s) {
                            ds.push(MucRdr2 {
                                tep: ten_tep.to_string(),
                                khoa: k,
                                goc: s.to_string(),
                                uu_tien,
                            });
                        }
                    }
                }
            }
        }
        _ => bail!("JSON phải là object hoặc mảng chuỗi"),
    }
    Ok(ds)
}

fn doc_chu_trich(p: &Path) -> Vec<MucRdr2> {
    let Ok(b) = std::fs::read(p) else {
        return Vec::new();
    };
    serde_json::from_slice::<Vec<MucRdr2>>(&b).unwrap_or_default()
}

fn luu_chu_trich(p: &Path, ds: &[MucRdr2]) -> Result<()> {
    duong_dan::ghi_file(p, &serde_json::to_vec(ds)?)?;
    Ok(())
}

fn thu_thap_moi_tep(goc: &Path, dir: &Path, ra: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            thu_thap_moi_tep(goc, &p, ra);
        } else if let Ok(rel) = p.strip_prefix(goc) {
            ra.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn tim_tep_dau_tien(dir: &Path, ext: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if let Some(f) = tim_tep_dau_tien(&p, ext) {
                return Some(f);
            }
        } else if p
            .extension()
            .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(ext))
        {
            return Some(p);
        }
    }
    None
}
