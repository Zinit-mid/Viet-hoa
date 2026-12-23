//! Tích hợp `vgmstream-cli` (`vgmstream/vgmstream`, ISC/MIT) tải tự động vào `cong_cu\vgmstream\`.
//!
//! Hỗ trợ giải mã hầu hết định dạng âm thanh game: `.wem` (Wwise), `.fsb` (FMOD),
//! `.acb`/`.awb`/`.hca` (CRIWARE), `.bnk`, `.sab`, `.xwb`, `.adx`... sang `.wav`.

use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};

use crate::duong_dan;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const API_LATEST: &str = "https://api.github.com/repos/vgmstream/vgmstream/releases/latest";

pub fn duong_exe() -> PathBuf {
    duong_dan::cong_cu().join("vgmstream").join("vgmstream-cli.exe")
}

pub fn co_san() -> bool {
    duong_exe().is_file()
}

/// Tải và giải nén toàn bộ bộ `vgmstream-win64.zip` (gồm `vgmstream-cli.exe` và các DLL đi kèm)
/// vào `cong_cu\vgmstream\`.
pub fn tai(bao: &dyn Fn(&str)) -> Result<PathBuf> {
    let exe = duong_exe();
    if exe.is_file() {
        return Ok(exe);
    }
    bao("Đang kiểm tra bản phát hành vgmstream mới nhất trên GitHub...");
    let resp: serde_json::Value = ureq::get(API_LATEST)
        .set("User-Agent", "VietHoa-App")
        .timeout(std::time::Duration::from_secs(30))
        .call()
        .context("gọi GitHub API vgmstream thất bại")?
        .into_json()
        .context("đọc JSON release vgmstream")?;
    let assets = resp["assets"]
        .as_array()
        .ok_or_else(|| anyhow!("không thấy danh sách file trong release vgmstream"))?;
    let asset = assets
        .iter()
        .find(|a| a["name"].as_str() == Some("vgmstream-win64.zip"))
        .ok_or_else(|| anyhow!("không tìm thấy vgmstream-win64.zip trong release mới nhất"))?;
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or_else(|| anyhow!("thiếu link tải vgmstream-win64.zip"))?;
    bao("Đang tải vgmstream-win64.zip từ GitHub...");
    let r = ureq::get(url)
        .set("User-Agent", "VietHoa-App")
        .timeout(std::time::Duration::from_secs(180))
        .call()
        .context("tải vgmstream-win64.zip thất bại")?;
    let mut bytes = Vec::new();
    r.into_reader()
        .take(100 << 20)
        .read_to_end(&mut bytes)
        .context("đọc dữ liệu zip vgmstream")?;

    let thu_muc = duong_dan::cong_cu().join("vgmstream");
    fs::create_dir_all(&thu_muc)?;
    bao("Đang giải nén vgmstream-cli.exe và DLL...");
    let mut ar = zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("mở zip vgmstream")?;
    for i in 0..ar.len() {
        let mut entry = ar.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let dich = thu_muc.join(&rel);
        if entry.is_dir() {
            let _ = fs::create_dir_all(&dich);
        } else {
            if let Some(cha) = dich.parent() {
                fs::create_dir_all(cha)?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            fs::write(&dich, &buf).with_context(|| format!("ghi {}", dich.display()))?;
        }
    }
    if !exe.is_file() {
        bail!("không thấy vgmstream-cli.exe sau khi giải nén");
    }
    Ok(exe)
}

/// Giải mã file âm thanh game bất kỳ (`.wem`, `.fsb`, `.acb`, `.awb`, `.bnk`, `.sab`...) sang `.wav`.
pub fn giai_ma_sang_wav(vao: &Path, ra: &Path) -> bool {
    let exe = duong_exe();
    if !exe.is_file() {
        return false;
    }
    if let Some(cha) = ra.parent() {
        let _ = fs::create_dir_all(cha);
    }
    Command::new(&exe)
        .creation_flags(CREATE_NO_WINDOW)
        .arg("-o")
        .arg(ra)
        .arg(vao)
        .output()
        .map(|o| o.status.success() && ra.is_file())
        .unwrap_or(false)
}
