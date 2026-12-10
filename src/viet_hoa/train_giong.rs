//! Train giọng thuyết minh bằng LoRA trên VieNeu-TTS v3 Turbo.
//! Quy trình:
//! 1. Từ 1 hoặc nhiều video/audio dài (10–30 phút, 1 người nói) → ffmpeg tách audio →
//!    (tùy chọn) lọc nhạc nền UVR → faster-whisper chép lời tiếng Việt + mốc thời gian →
//!    cắt thành các clip 3–14 s vào `du_lieu/giong_train/<id>/dataset/{raw_audio,metadata.csv}`.
//! 2. Tải 1 lần mã nguồn `finetune/` của VieNeu-TTS (commit ghim) vào `cong_cu/vieneu_finetune/`
//!    và cài gói phụ trợ (`peft`, `accelerate`, `pyarrow`) vào Python của VieNeu (giữ nguyên
//!    phiên bản torch/vieneu đang có qua `pip freeze`).
//! 3. Chạy `scripts/train_giong.py`: `prepare_dataset` → `train_lora --merge` → `make_voice`.
//!    Model hoàn chỉnh nằm ở `du_lieu/giong_train/<id>/output/merged`, dùng được ngay trong
//!    Thuyết minh phim và Nghe thử.

use std::fs;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::duong_dan;
use crate::viet_hoa::giong_vieneu as gv;

const VIENEU_SHA: &str = "e5013a1cadc2c754e292edc89bc7da0abfb42c96";
const VIENEU_ZIP_URL: &str =
    "https://codeload.github.com/pnnbao97/VieNeu-TTS/zip/e5013a1cadc2c754e292edc89bc7da0abfb42c96";

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GiongTrain {
    pub id: String,
    pub ten: String,
    pub mo_ta: String,
    /// "male" | "female" | ""
    pub gioi_tinh: String,
    pub so_clip: usize,
    pub tong_giay: f32,
    pub da_train: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipMau {
    pub file: String,
    pub chu: String,
    pub giay: f32,
}

pub struct TuyChuanBi {
    pub ten: String,
    pub mo_ta: String,
    pub gioi_tinh: String,
    pub nguon: Vec<PathBuf>,
    pub mo_hinh_whisper: String,
    /// true = nối thêm clip mới vào bộ dữ liệu cùng tên (giữ clip cũ)
    pub gop_them: bool,
}

pub struct TuyTrain {
    pub id: String,
    pub epochs: u32,
    pub rank: u32,
    pub train_sau: bool,
    pub grad_checkpoint: bool,
    pub lam_lai_parquet: bool,
}

pub fn thu_muc_goc() -> PathBuf {
    duong_dan::du_lieu().join("giong_train")
}

pub fn thu_muc_giong(id: &str) -> PathBuf {
    thu_muc_goc().join(id)
}

pub fn thu_muc_merged(id: &str) -> PathBuf {
    thu_muc_giong(id).join("output").join("merged")
}

pub fn slug_tu_ten(ten: &str) -> String {
    let mut s = String::new();
    for ch in ten.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
        } else if matches!(ch, ' ' | '-' | '_') && !s.ends_with('_') {
            s.push('_');
        }
    }
    let s = s.trim_matches('_').to_string();
    if s.is_empty() {
        format!(
            "giong_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(1)
        )
    } else {
        s
    }
}

pub fn liet_ke() -> Vec<GiongTrain> {
    let goc = thu_muc_goc();
    let Ok(rd) = fs::read_dir(&goc) else {
        return Vec::new();
    };
    let mut ds = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let tt = p.join("thong_tin.json");
        if let Ok(b) = fs::read(&tt) {
            if let Ok(mut g) = serde_json::from_slice::<GiongTrain>(&b) {
                if g.id.is_empty() {
                    g.id = e.file_name().to_string_lossy().into_owned();
                }
                g.da_train = p
                    .join("output")
                    .join("merged")
                    .join("voices_v3_turbo.json")
                    .is_file();
                ds.push(g);
            }
        }
    }
    ds.sort_by(|a, b| a.ten.to_lowercase().cmp(&b.ten.to_lowercase()));
    ds
}

pub fn liet_ke_da_train() -> Vec<GiongTrain> {
    liet_ke().into_iter().filter(|g| g.da_train).collect()
}

pub fn doc_thong_tin(id: &str) -> Option<GiongTrain> {
    let p = thu_muc_giong(id).join("thong_tin.json");
    let b = fs::read(p).ok()?;
    let mut g: GiongTrain = serde_json::from_slice(&b).ok()?;
    if g.id.is_empty() {
        g.id = id.to_string();
    }
    g.da_train = thu_muc_merged(id).join("voices_v3_turbo.json").is_file();
    Some(g)
}

fn luu_thong_tin(g: &GiongTrain) -> Result<()> {
    let dir = thu_muc_giong(&g.id);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("thong_tin.json"), serde_json::to_vec_pretty(g)?)?;
    Ok(())
}

pub fn doc_clips(id: &str) -> Vec<ClipMau> {
    let ds_dir = thu_muc_giong(id).join("dataset");
    let csv = ds_dir.join("metadata.csv");
    let Ok(nd) = fs::read_to_string(csv) else {
        return Vec::new();
    };
    let mut ra = Vec::new();
    for line in nd.lines() {
        let Some((f, chu)) = line.split_once('|') else {
            continue;
        };
        let f = f.trim();
        let chu = chu.trim();
        if f.is_empty() || chu.is_empty() {
            continue;
        }
        let wav = ds_dir.join("raw_audio").join(f);
        let giay = fs::metadata(&wav)
            .map(|m| m.len().saturating_sub(44) as f32 / (24000.0 * 2.0))
            .unwrap_or(0.0);
        ra.push(ClipMau {
            file: f.to_string(),
            chu: chu.to_string(),
            giay,
        });
    }
    ra
}

pub fn luu_clips(id: &str, clips: &[ClipMau]) -> Result<()> {
    let ds_dir = thu_muc_giong(id).join("dataset");
    let raw_dir = ds_dir.join("raw_audio");
    fs::create_dir_all(&raw_dir)?;
    let mut lines = Vec::with_capacity(clips.len());
    let mut giu = std::collections::HashSet::new();
    let mut tong = 0.0f32;
    for c in clips {
        let chu = c.chu.replace(['|', '\r', '\n'], " ").trim().to_string();
        if chu.is_empty() {
            continue;
        }
        lines.push(format!("{}|{}", c.file, chu));
        giu.insert(c.file.clone());
        tong += c.giay;
    }
    fs::write(ds_dir.join("metadata.csv"), lines.join("\n"))?;
    if let Ok(rd) = fs::read_dir(&raw_dir) {
        for e in rd.flatten() {
            let ten = e.file_name().to_string_lossy().into_owned();
            if !giu.contains(&ten) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    // xóa train.parquet cũ vì dữ liệu đã đổi
    let _ = fs::remove_file(ds_dir.join("train.parquet"));
    if let Some(mut tt) = doc_thong_tin(id) {
        tt.so_clip = lines.len();
        tt.tong_giay = tong;
        luu_thong_tin(&tt)?;
    }
    Ok(())
}

pub fn xoa_giong(id: &str) -> Result<()> {
    let dir = thu_muc_giong(id);
    if dir.is_dir() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

fn an(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

fn tim_ffmpeg() -> Result<PathBuf> {
    let p = crate::video_studio::tim_ffmpeg();
    if p.is_file() {
        return Ok(p);
    }
    bail!("chưa có ffmpeg (Cài đặt > Tải công cụ)")
}

/// Bước 1: Từ video/audio dài → nghe lời bằng Whisper → cắt clip 3–14 s vào dataset.
pub fn chuan_bi_tu_video(
    tuy: &TuyChuanBi,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
    tien: &dyn Fn(usize, usize),
) -> Result<Option<GiongTrain>> {
    if tuy.nguon.is_empty() {
        bail!("chưa chọn file video hoặc audio nào");
    }
    let ffmpeg = tim_ffmpeg()?;
    let py = duong_dan::python()
        .ok_or_else(|| anyhow!("chưa có Python riêng (Cài đặt > Tải công cụ)"))?;
    let kb_nghe = duong_dan::goc().join("scripts").join("nghe_phim.py");
    if !kb_nghe.is_file() {
        bail!("thiếu {}", kb_nghe.display());
    }

    let id = slug_tu_ten(&tuy.ten);
    let giong_dir = thu_muc_giong(&id);
    let ds_dir = giong_dir.join("dataset");
    let raw_dir = ds_dir.join("raw_audio");
    let tam_dir = giong_dir.join("tam");
    fs::create_dir_all(&raw_dir)?;
    fs::create_dir_all(&tam_dir)?;

    let mut clips: Vec<ClipMau> = if tuy.gop_them {
        doc_clips(&id)
    } else {
        Vec::new()
    };
    let mut so_clip: usize = clips
        .iter()
        .filter_map(|c| {
            c.file
                .strip_prefix("clip_")
                .and_then(|s| s.strip_suffix(".wav"))
                .and_then(|s| s.parse::<usize>().ok())
        })
        .max()
        .unwrap_or(clips.len());
    let mut tong_giay: f32 = clips.iter().map(|c| c.giay).sum();
    let tong_file = tuy.nguon.len();

    for (idx, src) in tuy.nguon.iter().enumerate() {
        if dung.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let ten_f = src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        bao(&format!(
            "File {}/{}: đang tách âm thanh ({ten_f})...",
            idx + 1,
            tong_file
        ));
        let wav_goc = tam_dir.join(format!("nguon_{idx}.wav"));
        let st = an(&mut Command::new(&ffmpeg))
            .args([
                "-nostdin",
                "-y",
                "-v",
                "error",
                "-i",
                &src.to_string_lossy(),
                "-vn",
                "-ac",
                "1",
                "-ar",
                "24000",
                "-c:a",
                "pcm_s16le",
                &wav_goc.to_string_lossy(),
            ])
            .status()?;
        if !st.success() || !wav_goc.is_file() {
            bail!("ffmpeg không tách được âm thanh từ {ten_f}");
        }
        if dung.load(Ordering::Relaxed) {
            return Ok(None);
        }

        bao(&format!(
            "File {}/{}: Whisper đang nghe lời tiếng Việt ({ten_f})...",
            idx + 1,
            tong_file
        ));
        let kq_json = tam_dir.join(format!("nghe_{idx}.json"));
        let viec_json = tam_dir.join(format!("viec_nghe_{idx}.json"));
        let mo_hinh_dir = duong_dan::du_lieu().join("mo_hinh_whisper");
        fs::create_dir_all(&mo_hinh_dir)?;
        let mut dll: Vec<String> = Vec::new();
        if let Some(vn) = gv::tim_vieneu() {
            if let Some(p) = vn.python.parent().and_then(|x| x.parent()) {
                let d = p
                    .join("Lib")
                    .join("site-packages")
                    .join("torch")
                    .join("lib");
                if d.is_dir() {
                    dll.push(d.to_string_lossy().into_owned());
                }
            }
        }
        let cfg = json!({
            "nguon": wav_goc.to_string_lossy(),
            "ffmpeg": ffmpeg.to_string_lossy(),
            "mo_hinh": tuy.mo_hinh_whisper,
            "mo_hinh_cpu": "small",
            "mo_hinh_dir": mo_hinh_dir.to_string_lossy(),
            "ngon_ngu": "vi",
            "gpu": true,
            "cho_cpu": true,
            "ra": kq_json.to_string_lossy(),
            "dll": dll,
        });
        fs::write(&viec_json, serde_json::to_vec(&cfg)?)?;

        let mut cmd = Command::new(&py);
        an(&mut cmd)
            .arg("-I")
            .arg(&kb_nghe)
            .arg(&viec_json)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1")
            .env("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
            .env_remove("PYTHONPATH")
            .env_remove("PYTHONHOME")
            .current_dir(&tam_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut con = cmd.spawn()?;
        let out = con
            .stdout
            .take()
            .ok_or_else(|| anyhow!("không đọc được đầu ra Whisper"))?;
        for line in BufReader::new(out).lines() {
            let d = line.unwrap_or_default();
            if dung.load(Ordering::Relaxed) {
                let _ = con.kill();
                let _ = con.wait();
                return Ok(None);
            }
            let t: Vec<&str> = d.split_whitespace().collect();
            if t.first() == Some(&"TIEN") && t.len() >= 3 {
                let a: f64 = t[1].parse().unwrap_or(0.0);
                let b: f64 = t[2].parse().unwrap_or(1.0);
                tien(a as usize, b.max(1.0) as usize);
            }
        }
        let st = con.wait()?;
        if !st.success() || !kq_json.is_file() {
            bail!("Whisper không nghe được file {ten_f}");
        }

        // Đọc các đoạn Whisper và gom thành clip 3.0–14.0 giây
        let v: serde_json::Value = serde_json::from_slice(&fs::read(&kq_json)?)?;
        let doans = v["doan"].as_array().cloned().unwrap_or_default();
        let mut gop: Vec<(f64, f64, String)> = Vec::new();
        for d in doans {
            let a = d["a"].as_f64().unwrap_or(0.0);
            let b = d["b"].as_f64().unwrap_or(0.0);
            let chu = d["chu"]
                .as_str()
                .unwrap_or("")
                .replace(['|', '\r', '\n'], " ")
                .trim()
                .to_string();
            if chu.is_empty() || b <= a {
                continue;
            }
            if let Some(cuoi) = gop.last_mut() {
                let khoang = a - cuoi.1;
                let dai_moi = b - cuoi.0;
                if (cuoi.1 - cuoi.0) < 4.0 && khoang <= 0.6 && dai_moi <= 13.5 {
                    cuoi.1 = b;
                    cuoi.2.push(' ');
                    cuoi.2.push_str(&chu);
                    continue;
                }
            }
            gop.push((a, b, chu));
        }

        let hop_le: Vec<(f64, f64, String)> = gop
            .into_iter()
            .filter(|(a, b, c)| {
                let dur = b - a;
                (2.5..=14.8).contains(&dur) && c.split_whitespace().count() >= 3
            })
            .collect();
        let tong_cat = hop_le.len();
        bao(&format!(
            "File {}/{}: đang cắt {tong_cat} clip giọng...",
            idx + 1,
            tong_file
        ));
        for (k, (a, b, chu)) in hop_le.into_iter().enumerate() {
            if dung.load(Ordering::Relaxed) {
                return Ok(None);
            }
            so_clip += 1;
            let file = format!("clip_{so_clip:04}.wav");
            let dich = raw_dir.join(&file);
            let bat_dau = (a - 0.05).max(0.0);
            let dai = (b - bat_dau + 0.08).min(15.0);
            let st = an(&mut Command::new(&ffmpeg))
                .args([
                    "-nostdin",
                    "-y",
                    "-v",
                    "error",
                    "-ss",
                    &format!("{bat_dau:.3}"),
                    "-t",
                    &format!("{dai:.3}"),
                    "-i",
                    &wav_goc.to_string_lossy(),
                    "-ac",
                    "1",
                    "-ar",
                    "24000",
                    "-c:a",
                    "pcm_s16le",
                    &dich.to_string_lossy(),
                ])
                .status()?;
            if st.success() && dich.is_file() {
                tong_giay += dai as f32;
                clips.push(ClipMau {
                    file,
                    chu,
                    giay: dai as f32,
                });
            }
            if k % 10 == 0 || k + 1 == tong_cat {
                tien(k + 1, tong_cat.max(1));
            }
        }
    }

    let _ = fs::remove_dir_all(&tam_dir);
    if clips.is_empty() {
        bail!("không cắt được clip hợp lệ nào (cần giọng nói tiếng Việt rõ, mỗi câu 3–14 giây)");
    }

    let tt = GiongTrain {
        id: id.clone(),
        ten: tuy.ten.trim().to_string(),
        mo_ta: tuy.mo_ta.trim().to_string(),
        gioi_tinh: tuy.gioi_tinh.clone(),
        so_clip: clips.len(),
        tong_giay,
        da_train: false,
    };
    luu_thong_tin(&tt)?;
    luu_clips(&id, &clips)?;
    Ok(Some(tt))
}

/// Tải thư mục `finetune/` của VieNeu-TTS vào `cong_cu/vieneu_finetune/` (chỉ tải 1 lần).
fn dam_bao_ma_finetune(bao: &dyn Fn(&str)) -> Result<PathBuf> {
    let dir = duong_dan::cong_cu().join("vieneu_finetune");
    if dir.join("train_lora.py").is_file()
        && dir.join("prepare_dataset.py").is_file()
        && dir.join("make_voice.py").is_file()
        && dir.join("vieneu_lora").join("lora.py").is_file()
    {
        return Ok(dir);
    }
    bao("Đang tải bộ script train LoRA của VieNeu-TTS (~100 KB)...");
    let resp = ureq::get(VIENEU_ZIP_URL)
        .timeout(std::time::Duration::from_secs(60))
        .call()
        .map_err(|e| anyhow!("không tải được VieNeu finetune: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader().read_to_end(&mut buf)?;
    let mut zip = zip::ZipArchive::new(Cursor::new(buf))?;
    let prefix = format!("VieNeu-TTS-{VIENEU_SHA}/finetune/");
    fs::create_dir_all(&dir)?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let name = f.name()?.into_owned();
        let Some(rel) = name.strip_prefix(&prefix) else {
            continue;
        };
        if rel.is_empty() || rel.ends_with('/') || rel.starts_with("tests/") {
            continue;
        }
        let dich = dir.join(rel);
        if let Some(p) = dich.parent() {
            fs::create_dir_all(p)?;
        }
        let mut nd = Vec::new();
        f.read_to_end(&mut nd)?;
        fs::write(dich, nd)?;
    }
    if !dir.join("train_lora.py").is_file() {
        bail!("không giải nén được mã nguồn finetune của VieNeu-TTS");
    }
    Ok(dir)
}

fn tim_uv(vn: &gv::Vieneu) -> Option<PathBuf> {
    // 1. uv nằm trong thư mục app VieNeu (%LOCALAPPDATA%\com.vieneu.app\...)
    if let Some(p) = vn.python.ancestors().nth(3) {
        for cand in [
            p.join("uv.exe"),
            p.join("bin").join("uv.exe"),
            p.join("tools").join("uv.exe"),
        ] {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    // 2. uv trong PATH
    if let Ok(st) = an(&mut Command::new("uv"))
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if st.success() {
            return Some(PathBuf::from("uv"));
        }
    }
    None
}

/// Đảm bảo Python của VieNeu có các gói cần cho train LoRA (peft, accelerate, safetensors, pyarrow).
/// Hỗ trợ cả venv tạo bởi `uv` (không có sẵn pip) lẫn venv thường.
fn dam_bao_goi_finetune(vn: &gv::Vieneu, bao: &dyn Fn(&str)) -> Result<()> {
    let kt = an(&mut Command::new(&vn.python))
        .args(["-I", "-c", "import peft, accelerate, safetensors, pyarrow"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if kt.success() {
        return Ok(());
    }
    bao("Đang cài thư viện train LoRA (peft, accelerate, pyarrow) vào VieNeu...");
    let goi = ["peft>=0.13", "accelerate", "safetensors", "pyarrow"];

    // Cách 1: dùng `uv pip install` nếu có uv (chuẩn với venv của app VieNeu)
    if let Some(uv) = tim_uv(vn) {
        let out = an(&mut Command::new(&uv))
            .args(["pip", "install", "--python"])
            .arg(&vn.python)
            .args(goi)
            .output();
        if let Ok(o) = out {
            if o.status.success() {
                return Ok(());
            }
        }
    }

    // Cách 2: dùng `python -m pip` (nếu venv chưa có pip thì gọi ensurepip trước)
    let co_pip = an(&mut Command::new(&vn.python))
        .args(["-m", "pip", "--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !co_pip {
        bao("Venv VieNeu chưa có pip, đang bật ensurepip...");
        let _ = an(&mut Command::new(&vn.python))
            .args(["-m", "ensurepip", "--upgrade"])
            .output();
    }

    let out = an(&mut Command::new(&vn.python))
        .args([
            "-m",
            "pip",
            "install",
            "--disable-pip-version-check",
            "--upgrade-strategy",
            "only-if-needed",
        ])
        .args(goi)
        .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let cuoi: Vec<&str> = err
            .lines()
            .filter(|l| !l.trim().is_empty())
            .rev()
            .take(4)
            .collect();
        bail!(
            "không cài được peft/accelerate/pyarrow vào Python của VieNeu:\n{}",
            cuoi.into_iter().rev().collect::<Vec<_>>().join("\n")
        );
    }
    Ok(())
}

/// Bước 2: Train LoRA + merge + đóng gói giọng vào `du_lieu/giong_train/<id>/output/merged`.
pub fn train_lora(
    tuy: &TuyTrain,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
    tien: &dyn Fn(usize, usize),
) -> Result<bool> {
    let vn = gv::tim_vieneu().ok_or_else(|| {
        anyhow!("không tìm thấy VieNeu (bản GPU) – cài VieNeu GPU hoặc Cài đặt > Tải công cụ")
    })?;
    if !vn.gpu {
        bail!("train giọng cần GPU NVIDIA (CUDA) – máy đang dùng VieNeu bản CPU");
    }
    let tt =
        doc_thong_tin(&tuy.id).ok_or_else(|| anyhow!("không thấy dữ liệu giọng {}", tuy.id))?;
    let clips = doc_clips(&tuy.id);
    if clips.len() < 10 {
        bail!(
            "dữ liệu quá ít ({} clip) – cần ít nhất 10 clip (khuyên 100–300 clip, 10–30 phút)",
            clips.len()
        );
    }

    let ft_dir = dam_bao_ma_finetune(bao)?;
    dam_bao_goi_finetune(&vn, bao)?;

    // Chọn 1 clip đẹp (gần 5 giây nhất) để trích speaker embedding cho make_voice.py
    let ref_clip = clips
        .iter()
        .min_by(|a, b| {
            (a.giay - 5.0)
                .abs()
                .partial_cmp(&(b.giay - 5.0).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap();

    let giong_dir = thu_muc_giong(&tuy.id);
    let ds_dir = giong_dir.join("dataset");
    let out_dir = giong_dir.join("output");
    let ref_audio = ds_dir.join("raw_audio").join(&ref_clip.file);
    let tam = giong_dir.join("tam_train");
    fs::create_dir_all(&tam)?;

    let viec = json!({
        "che_do": "train",
        "finetune_dir": ft_dir.to_string_lossy(),
        "goc_dir": duong_dan::goc().to_string_lossy(),
        "dataset_dir": ds_dir.to_string_lossy(),
        "out_dir": out_dir.to_string_lossy(),
        "run_name": "output",
        "epochs": tuy.epochs.max(1),
        "rank": tuy.rank.max(4),
        "alpha": tuy.rank.max(4) * 2,
        "train_sau": tuy.train_sau,
        "grad_checkpoint": tuy.grad_checkpoint,
        "lam_lai_parquet": tuy.lam_lai_parquet,
        "ref_audio": ref_audio.to_string_lossy(),
        "ten": tt.ten,
        "mo_ta": if tt.mo_ta.is_empty() { "Giọng thuyết minh đã train".to_string() } else { tt.mo_ta.clone() },
        "gioi_tinh": tt.gioi_tinh,
    });
    let tep = tam.join("viec_train.json");
    fs::write(&tep, serde_json::to_vec(&viec)?)?;
    let kb = duong_dan::goc().join("scripts").join("train_giong.py");
    if !kb.is_file() {
        bail!("thiếu {}", kb.display());
    }

    let mut cmd = Command::new(&vn.python);
    an(&mut cmd)
        .arg("-I")
        .arg(&kb)
        .arg(&tep)
        .env("HF_HOME", &vn.hf_home)
        .env("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .current_dir(duong_dan::goc())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut con = cmd.spawn()?;
    let err = con.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let _ = e.read_to_string(&mut s);
            s
        })
    });
    let out = con
        .stdout
        .take()
        .ok_or_else(|| anyhow!("không đọc được đầu ra train"))?;
    let mut cuoi: Vec<String> = Vec::new();
    for line in BufReader::new(out).lines() {
        let d = line.unwrap_or_default();
        if dung.load(Ordering::Relaxed) {
            let _ = con.kill();
            let _ = con.wait();
            return Ok(false);
        }
        if let Some(rest) = d.strip_prefix("BUOC ") {
            bao(rest);
        } else if let Some(rest) = d.strip_prefix("LOG ") {
            bao(rest);
        } else if let Some(rest) = d.strip_prefix("XONG ") {
            let mut it = rest.split_whitespace();
            let a: usize = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let b: usize = it.next().and_then(|x| x.parse().ok()).unwrap_or(1);
            tien(a, b.max(1));
        } else if !d.trim().is_empty() && d != "HET" {
            cuoi.push(d);
            if cuoi.len() > 6 {
                cuoi.remove(0);
            }
        }
    }
    let st = con.wait()?;
    let loi = err.and_then(|h| h.join().ok()).unwrap_or_default();
    if dung.load(Ordering::Relaxed) {
        return Ok(false);
    }
    if !st.success() {
        let l: Vec<&str> = loi.lines().rev().take(4).collect();
        bail!(
            "Train giọng bị lỗi:\n{}\n{}",
            cuoi.join("\n"),
            l.into_iter().rev().collect::<Vec<_>>().join("\n")
        );
    }
    let mut tt_moi = tt;
    tt_moi.da_train = thu_muc_merged(&tuy.id)
        .join("voices_v3_turbo.json")
        .is_file();
    luu_thong_tin(&tt_moi)?;
    Ok(true)
}

/// Đọc thử 1 câu bằng giọng đã train → trả về đường dẫn file WAV.
pub fn doc_thu(id: &str, cau: &str, dung: &AtomicBool, bao: &dyn Fn(&str)) -> Result<PathBuf> {
    let tt = doc_thong_tin(id).ok_or_else(|| anyhow!("không thấy giọng {id}"))?;
    let merged = thu_muc_merged(id);
    if !merged.join("voices_v3_turbo.json").is_file() {
        bail!("giọng '{}' chưa train xong", tt.ten);
    }
    let dir = thu_muc_giong(id);
    // Dọn các file nghe thử cũ (bỏ qua nếu file đang được phát)
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let ten = e.file_name().to_string_lossy().into_owned();
            if ten.starts_with("nghe_thu") && ten.ends_with(".wav") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let ra = dir.join(format!("nghe_thu_{ts}.wav"));
    let tam = dir.join("tam_train");
    let viec = json!({
        "che_do": "doc_thu",
        "backbone": merged.to_string_lossy(),
        "ten": tt.ten,
        "cau": cau,
        "ra": ra.to_string_lossy(),
        "gpu": true,
    });
    gv::chay_kich_ban("train_giong.py", &viec, &tam, "Đọc thử giọng", dung, bao)?;
    if !ra.is_file() {
        bail!("không tạo được file đọc thử");
    }
    Ok(ra)
}

/// Đưa giọng đã train vào kho giọng mẫu của app (`du_lieu/giong_rieng/<id>.wav`, 48 kHz mono)
/// để dùng chung cho Lồng tiếng game, Clone giọng, Thuyết minh phim...
pub fn dua_vao_kho(id: &str) -> Result<PathBuf> {
    let dir = thu_muc_giong(id);
    let clips = doc_clips(id);
    let raw_dir = dir.join("dataset").join("raw_audio");
    let nguon = clips
        .iter()
        .min_by(|a, b| {
            (a.giay - 6.0)
                .abs()
                .partial_cmp(&(b.giay - 6.0).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| raw_dir.join(&c.file))
        .filter(|p| p.is_file())
        .or_else(|| {
            fs::read_dir(&dir)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .find(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("nghe_thu") && n.ends_with(".wav"))
                })
        })
        .ok_or_else(|| anyhow!("không tìm thấy clip mẫu của giọng '{id}' để đưa vào kho"))?;

    let kho = crate::viet_hoa::clone_giong::kho_giong();
    fs::create_dir_all(&kho)?;
    let dich = kho.join(format!("{id}.wav"));

    if let Ok(ffmpeg) = tim_ffmpeg() {
        let st = an(&mut Command::new(&ffmpeg))
            .args([
                "-nostdin",
                "-y",
                "-v",
                "error",
                "-i",
                &nguon.to_string_lossy(),
                "-ac",
                "1",
                "-ar",
                "48000",
                "-c:a",
                "pcm_s16le",
                &dich.to_string_lossy(),
            ])
            .status()?;
        if !st.success() || !dich.is_file() {
            fs::copy(&nguon, &dich)?;
        }
    } else {
        fs::copy(&nguon, &dich)?;
    }

    crate::them_giong::SO_LAN_LUU.fetch_add(1, Ordering::SeqCst);
    Ok(dich)
}
