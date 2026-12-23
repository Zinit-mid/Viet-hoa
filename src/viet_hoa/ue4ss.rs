//! Tích hợp `RE-UE4SS` (UE4SS-RE/RE-UE4SS, MIT) cài 1 bấm cho game Unreal Engine 4/5.
//!
//! Nhiều game UE5 (vd Remnant II) chặn tải mod `.pak` nếu không có UE4SS / Allow Asset Mods.
//! Mô-đun này tự tải gói `UE4SS_*.zip` mới nhất từ GitHub vào `cong_cu\ue4ss\`,
//! giải nén vào thư mục `Binaries\Win64` của game, và ghi sổ file để gỡ sạch 1 bấm.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};

use crate::duong_dan;

const API_LATEST: &str = "https://api.github.com/repos/UE4SS-RE/RE-UE4SS/releases/latest";
const TEN_SO: &str = "_ue4ss_viethoa.json";

/// Tìm thư mục `Binaries\Win64` (ưu tiên thư mục chứa `*-Win64-Shipping.exe`) trong thư mục game Unreal.
pub fn tim_bin_win64(goc: &Path) -> Option<PathBuf> {
    let mut ung_vien: Vec<PathBuf> = Vec::new();
    let mut hang = vec![(goc.to_path_buf(), 0usize)];
    while let Some((d, sau)) = hang.pop() {
        if sau > 4 {
            continue;
        }
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let ten = e.file_name().to_string_lossy().to_lowercase();
            if ten == "win64"
                && d.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("binaries"))
            {
                ung_vien.push(p);
                continue;
            }
            if !matches!(ten.as_str(), "content" | "paks" | "saved" | "engine" | "movies") {
                hang.push((p, sau + 1));
            }
        }
    }
    // ưu tiên thư mục chứa *-Win64-Shipping.exe
    if let Some(p) = ung_vien.iter().find(|dir| {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .ends_with("-win64-shipping.exe")
            })
    }) {
        return Some(p.clone());
    }
    ung_vien.into_iter().next()
}

pub fn da_cai(goc: &Path) -> bool {
    let Some(bin) = tim_bin_win64(goc) else {
        return false;
    };
    bin.join("dwmapi.dll").is_file() || bin.join("ue4ss").is_dir() || bin.join(TEN_SO).is_file()
}

fn duong_zip_cache() -> PathBuf {
    duong_dan::cong_cu().join("ue4ss").join("UE4SS_latest.zip")
}

/// Tải gói zip UE4SS mới nhất (cache ở `cong_cu\ue4ss\UE4SS_latest.zip`).
pub fn tai_zip(bao: &dyn Fn(&str)) -> Result<PathBuf> {
    let cache = duong_zip_cache();
    if cache.is_file() && fs::metadata(&cache).map(|m| m.len() > 100_000).unwrap_or(false) {
        return Ok(cache);
    }
    bao("Đang kiểm tra bản phát hành RE-UE4SS mới nhất trên GitHub...");
    let resp: serde_json::Value = ureq::get(API_LATEST)
        .set("User-Agent", "VietHoa-App")
        .timeout(std::time::Duration::from_secs(30))
        .call()
        .context("gọi GitHub API RE-UE4SS thất bại")?
        .into_json()
        .context("đọc JSON release RE-UE4SS")?;
    let assets = resp["assets"]
        .as_array()
        .ok_or_else(|| anyhow!("không thấy danh sách file trong release RE-UE4SS"))?;
    let asset = assets
        .iter()
        .find(|a| {
            let ten = a["name"].as_str().unwrap_or("");
            ten.starts_with("UE4SS_") && ten.ends_with(".zip")
        })
        .ok_or_else(|| anyhow!("không tìm thấy gói UE4SS_*.zip trong release mới nhất"))?;
    let ten = asset["name"].as_str().unwrap_or("UE4SS.zip");
    let url = asset["browser_download_url"]
        .as_str()
        .ok_or_else(|| anyhow!("thiếu link tải {ten}"))?;
    bao(&format!("Đang tải {ten} từ GitHub..."));
    let r = ureq::get(url)
        .set("User-Agent", "VietHoa-App")
        .timeout(std::time::Duration::from_secs(180))
        .call()
        .with_context(|| format!("tải {ten} thất bại"))?;
    let mut bytes = Vec::new();
    r.into_reader()
        .take(150 << 20)
        .read_to_end(&mut bytes)
        .context("đọc dữ liệu zip UE4SS")?;
    duong_dan::ghi_file(&cache, &bytes)?;
    Ok(cache)
}

/// Cài UE4SS vào `Binaries\Win64` của game Unreal. Trả về đường dẫn `Binaries\Win64`.
pub fn cai(goc: &Path, bao: &dyn Fn(&str)) -> Result<PathBuf> {
    let bin = tim_bin_win64(goc)
        .ok_or_else(|| anyhow!("Không tìm thấy thư mục Binaries\\Win64 trong {}", goc.display()))?;
    let zip_path = tai_zip(bao)?;
    bao(&format!("Đang giải nén UE4SS vào {}...", bin.display()));
    let f = fs::File::open(&zip_path).context("mở gói zip UE4SS")?;
    let mut ar = zip::ZipArchive::new(f).context("đọc zip UE4SS")?;
    let mut da_ghi: Vec<String> = Vec::new();
    for i in 0..ar.len() {
        let mut entry = ar.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let dich = bin.join(&rel);
        if entry.is_dir() {
            let _ = fs::create_dir_all(&dich);
        } else {
            if let Some(cha) = dich.parent() {
                fs::create_dir_all(cha)?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            fs::write(&dich, &buf).with_context(|| format!("ghi {}", dich.display()))?;
            da_ghi.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    if da_ghi.is_empty() {
        bail!("gói zip UE4SS rỗng");
    }
    let so = serde_json::to_string_pretty(&da_ghi)?;
    fs::write(bin.join(TEN_SO), so)?;
    Ok(bin)
}

/// Gỡ UE4SS khỏi `Binaries\Win64` của game Unreal.
pub fn go(goc: &Path) -> Result<usize> {
    let bin = tim_bin_win64(goc)
        .ok_or_else(|| anyhow!("Không tìm thấy thư mục Binaries\\Win64 trong {}", goc.display()))?;
    let mut xoa = 0usize;
    let tep_so = bin.join(TEN_SO);
    if let Ok(nd) = fs::read_to_string(&tep_so) {
        if let Ok(ds) = serde_json::from_str::<Vec<String>>(&nd) {
            for rel in ds {
                let p = bin.join(rel);
                if p.is_file() && fs::remove_file(&p).is_ok() {
                    xoa += 1;
                }
            }
        }
        let _ = fs::remove_file(&tep_so);
    }
    let dll = bin.join("dwmapi.dll");
    if dll.is_file() && fs::remove_file(&dll).is_ok() {
        xoa += 1;
    }
    let tm = bin.join("ue4ss");
    if tm.is_dir() && fs::remove_dir_all(&tm).is_ok() {
        xoa += 1;
    }
    Ok(xoa)
}
