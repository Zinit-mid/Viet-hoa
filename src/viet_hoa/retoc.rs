//! Tích hợp `retoc` (trumank/retoc, MIT) để giải nén và đóng gói UE5 IoStore (`.utoc` / `.ucas`).
//!
//! - Tự tải bản phát hành chính thức `retoc` v0.1.5 (ghim SHA-256) vào `cong_cu\retoc\retoc.exe`.
//! - `giai_nen_iostore`: chạy `retoc to-legacy` để giải nén `.utoc`/`.ucas` ra thư mục thường.
//! - `dong_goi_iostore`: chạy `retoc to-zen` để đóng gói thư mục mod thành bộ `.utoc`/`.ucas`/`.pak`.

use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};

use crate::duong_dan;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const URL_RETOC: &str =
    "https://github.com/trumank/retoc/releases/download/v0.1.5/retoc_cli-x86_64-pc-windows-msvc.zip";
const SHA256_RETOC: &str = "cc036b06ad3bdcf7003690b00d82719980c374e48a95bf0654f9959148d263aa";

pub fn duong_exe() -> PathBuf {
    duong_dan::cong_cu().join("retoc").join("retoc.exe")
}

pub fn co_san() -> bool {
    duong_exe().is_file()
}

/// Kiểm tra trong thư mục game có file `.utoc` (UE5 IoStore) hay không, trả thư mục `Paks` chứa nó.
pub fn tim_iostore(goc: &Path) -> Option<PathBuf> {
    let paks = super::unreal::nhan_dang(goc)?;
    for p in paks {
        let Some(dir) = p.parent() else { continue };
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            if e.file_name()
                .to_string_lossy()
                .to_lowercase()
                .ends_with(".utoc")
            {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

/// Tải và giải nén `retoc.exe` (kiểm tra SHA-256) vào `cong_cu\retoc\retoc.exe`.
pub fn tai(bao: &dyn Fn(&str)) -> Result<PathBuf> {
    let dich = duong_exe();
    if dich.is_file() {
        return Ok(dich);
    }
    bao("Đang tải retoc v0.1.5 (UE5 IoStore) từ GitHub...");
    let resp = ureq::get(URL_RETOC)
        .timeout(std::time::Duration::from_secs(180))
        .call()
        .context("tải retoc từ GitHub thất bại")?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(100 << 20)
        .read_to_end(&mut bytes)
        .context("đọc dữ liệu zip retoc")?;
    let mut h = Sha256::new();
    h.update(&bytes);
    let hex: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hex != SHA256_RETOC {
        bail!("SHA-256 của gói retoc không khớp ({hex})");
    }
    bao("Đang giải nén retoc.exe...");
    let mut ar = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("mở zip retoc")?;
    let mut thay = false;
    for i in 0..ar.len() {
        let mut f = ar.by_index(i)?;
        let ten = f.name()?.to_lowercase();
        if ten.ends_with("retoc.exe") {
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            duong_dan::ghi_file(&dich, &buf)?;
            thay = true;
            break;
        }
    }
    if !thay {
        bail!("không thấy retoc.exe trong gói zip tải về");
    }
    Ok(dich)
}

/// Giải nén IoStore (`.utoc`/`.ucas`) trong `thu_muc_paks` sang thư mục `ra` bằng `retoc to-legacy`.
pub fn giai_nen_iostore(
    thu_muc_paks: &Path,
    ra: &Path,
    khoa_aes: Option<&str>,
    bao: &dyn Fn(&str),
) -> Result<()> {
    let exe = tai(bao)?;
    fs::create_dir_all(ra)?;
    bao("Đang chạy retoc to-legacy (giải nén IoStore)...");
    let mut cmd = Command::new(&exe);
    cmd.creation_flags(CREATE_NO_WINDOW);
    if let Some(k) = khoa_aes.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--aes-key").arg(k);
    }
    cmd.arg("to-legacy").arg(thu_muc_paks).arg(ra);
    let out = cmd.output().context("chạy retoc.exe")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.trim();
        return Err(anyhow!(
            "retoc lỗi: {}",
            if msg.is_empty() {
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            } else {
                msg.chars().take(400).collect()
            }
        ));
    }
    Ok(())
}

/// Đóng gói thư mục mod thành UE5 IoStore (`.utoc`/`.ucas`/`.pak`) bằng `retoc to-zen`.
#[allow(dead_code)]
pub fn dong_goi_iostore(
    nguon: &Path,
    dich_utoc: &Path,
    phien_ban_ue: &str,
    bao: &dyn Fn(&str),
) -> Result<()> {
    let exe = tai(bao)?;
    bao("Đang chạy retoc to-zen (đóng gói IoStore)...");
    let out = Command::new(&exe)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["to-zen", "--version", phien_ban_ue])
        .arg(nguon)
        .arg(dich_utoc)
        .output()
        .context("chạy retoc.exe")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("retoc to-zen lỗi: {}", err.trim());
    }
    Ok(())
}
