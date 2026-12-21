//! Lồng tiếng CHUNG cho game bất kỳ có file thoại rời (wav / ogg / mp3 / flac / opus):
//! quét file âm thanh → ghép với câu phụ đề đã dịch (theo tên file ↔ khóa chữ, hoặc bảng CSV tự sửa) →
//! nhóm theo người nói → giọng mẫu (kho giọng riêng hoặc nhái giọng gốc) → VieNeu → mã hóa lại đúng định dạng
//! gốc (ffmpeg) → gói `LongTieng\` + cài / gỡ có sao lưu. Game dùng gói riêng (Wwise .wem, FSB, .bank...) cần
//! công cụ riêng như Crimson Desert / Tomb Raider.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

use super::cd_giong::lam_sach_loi;
use super::{giong_vieneu as gv, phien_am, wwise};
use crate::duong_dan;

pub const DUOI: [&str; 5] = ["wav", "ogg", "mp3", "flac", "opus"];
pub const DUOI_PAK: [&str; 6] = ["wav", "ogg", "mp3", "flac", "opus", "wem"];
pub const TEN_MOD_UNREAL: &str = "pakchunk99-viethoa-voice_P.pak";

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Clip {
    /// đường dẫn tương đối trong thư mục game (dấu /), hoặc đường dẫn trong `.pak` so với `../../../`
    pub rel: String,
    pub giay: f64,
    pub sr: u32,
    pub kenh: u32,
    pub nguoi: String,
    pub en: Option<String>,
    pub vi: Option<String>,
    /// Đường dẫn tương đối của file `.pak` (nếu âm thanh nằm trong gói Unreal `.pak`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pak: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct MetaPakUnreal {
    thu_muc_paks: PathBuf,
    phien_ban_pak: u32,
    so_ten_nen: usize,
}

pub enum KetQuaQuetPak {
    Co(Vec<Clip>),
    KhongCo {
        so_pak: usize,
        tong_file: usize,
        so_bnk: usize,
        so_uexp_am: usize,
        vi_du: Vec<String>,
        pak_loi: Vec<String>,
    },
}

fn ffmpeg_bin(ten: &str) -> PathBuf {
    duong_dan::cong_cu().join("ffmpeg").join("bin").join(ten)
}

fn an(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

fn id_clip(rel: &str) -> String {
    format!("{:x}", md5::compute(rel.as_bytes()))[..12].to_string()
}

/// (giây, tần số, số kênh) của file âm thanh.
fn do_thong_tin(p: &Path) -> Option<(f64, u32, u32)> {
    let mut c = Command::new(ffmpeg_bin("ffprobe.exe"));
    an(&mut c)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=sample_rate,channels",
            "-of",
            "json",
        ])
        .arg(p)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let o = c.output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).ok()?;
    let giay = v["format"]["duration"].as_str()?.parse::<f64>().ok()?;
    let s = v["streams"].get(0)?;
    let sr = s["sample_rate"]
        .as_str()
        .and_then(|x| x.parse().ok())
        .unwrap_or(44100);
    let kenh = s["channels"].as_u64().unwrap_or(1) as u32;
    Some((giay, sr, kenh))
}

fn duoi_hop_le(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| DUOI.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Quét file âm thanh rời của game (bỏ file < 3 KB hoặc > 40 MB: tiếng động / nhạc nền dài).
pub fn quet(thu_muc: &Path, bao: &(dyn Fn(&str) + Sync), dung: &AtomicBool) -> Vec<Clip> {
    let mut ds: Vec<PathBuf> = Vec::new();
    let mut cho = vec![thu_muc.to_path_buf()];
    while let Some(d) = cho.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                cho.push(p);
            } else if duoi_hop_le(&p) {
                let kich = e.metadata().map(|m| m.len()).unwrap_or(0);
                if (3_000..40_000_000).contains(&kich) {
                    ds.push(p);
                }
            }
        }
    }
    ds.sort();
    bao(&format!(
        "Tìm thấy {} file âm thanh – đang đo thời lượng...",
        ds.len()
    ));
    let xong = AtomicUsize::new(0);
    let kq: std::sync::Mutex<Vec<Clip>> = Default::default();
    let tiep = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| loop {
                let i = tiep.fetch_add(1, Ordering::Relaxed);
                if i >= ds.len() || dung.load(Ordering::Relaxed) {
                    return;
                }
                if let Some((giay, sr, kenh)) = do_thong_tin(&ds[i]) {
                    let rel = ds[i]
                        .strip_prefix(thu_muc)
                        .unwrap_or(&ds[i])
                        .to_string_lossy()
                        .replace('\\', "/");
                    kq.lock().unwrap().push(Clip {
                        rel,
                        giay,
                        sr,
                        kenh,
                        ..Default::default()
                    });
                }
                let n = xong.fetch_add(1, Ordering::Relaxed) + 1;
                if n % 500 == 0 {
                    bao(&format!("Đang đo thời lượng {n}/{}", ds.len()));
                }
            });
        }
    });
    let mut v = kq.into_inner().unwrap();
    v.sort_by(|a, b| a.rel.cmp(&b.rel));
    gan_nguoi_noi(&mut v);
    v
}

fn duoi_pak_hop_le(duong: &str) -> bool {
    let d = duong.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    DUOI_PAK.iter().any(|x| *x == d)
}

/// Kiểm tra đường dẫn nằm trong thư mục bản địa hóa `/l10n/<mã>/` thuộc ngôn ngữ không phải tiếng Anh.
/// Giữ lại `en`, `en-*`, `int` (International của Unreal), `english` và các thư mục không phải mã ngôn ngữ.
fn la_l10n_khong_phai_anh(thap: &str) -> bool {
    const KHAC: [&str; 17] = [
        "fr", "de", "es", "it", "ru", "ja", "zh", "ko", "pt", "pl", "tr", "ar", "th", "nl", "sv",
        "cs", "hu",
    ];
    if let Some(pos) = thap.find("/l10n/") {
        let sau = &thap[pos + 6..];
        let ma = sau.split('/').next().unwrap_or("");
        let goc = ma.split(['-', '_']).next().unwrap_or("");
        if KHAC.contains(&goc) {
            return true;
        }
    }
    false
}

fn bo_qua_uexp_khong_phai_thoai(thap: &str) -> bool {
    [
        "sound_mix",
        "soundmix",
        "soundclass",
        "sound_class",
        "attenuation",
        "concurrency",
        "submix",
        "/music/",
        "/mus_",
        "/amb_",
        "/ambience/",
        "/ambient/",
        "/sfx/",
        "/foley/",
        "/weapons/",
        "/impacts/",
        "/footsteps/",
        "/ui/",
    ]
    .iter()
    .any(|k| thap.contains(k))
}

fn la_uexp_thoai(thap: &str) -> bool {
    thap.ends_with(".uexp")
        && !bo_qua_uexp_khong_phai_thoai(thap)
        && [
            "/dialog",
            "/dialogue",
            "/voice",
            "/vo/",
            "/vo_",
            "_vo_",
            "/speech",
            "/cinematic",
            "/cutscene",
            "/narrat",
            "/conversation",
            "/npc/",
            "/characters/",
        ]
        .iter()
        .any(|k| thap.contains(k))
}

fn la_uexp_am_thanh(thap: &str) -> bool {
    thap.ends_with(".uexp")
        && !bo_qua_uexp_khong_phai_thoai(thap)
        && ["/audio", "/sound", "/voice", "/dialog", "/speech", "/vo/"]
            .iter()
            .any(|k| thap.contains(k))
}

fn doc_thong_tin_bytes(rel: &str, bytes: &[u8], tam_dir: &Path, id: usize) -> Option<(f64, u32, u32)> {
    let duoi = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if duoi == "uexp" {
        let ogg = viet_hoa_core::unreal_soundwave::trich_ogg(bytes)?;
        let (giay, sr, kenh) = viet_hoa_core::unreal_soundwave::doc_thong_tin_ogg(ogg)?;
        return (0.25..=120.0).contains(&giay).then_some((giay, sr, kenh));
    }
    if duoi == "ogg" {
        if let Some(info) = viet_hoa_core::unreal_soundwave::doc_thong_tin_ogg(bytes) {
            return Some(info);
        }
    }
    if duoi == "wem" {
        let (x, sr) = super::wem_giai_ma::giai_ma(bytes).ok()?;
        let giay = x.len() as f64 / sr.max(1) as f64;
        return (giay > 0.05).then_some((giay, sr, 1));
    }
    if duoi == "wav" {
        let (x, sr) = wwise::doc_wav(bytes).ok()?;
        let giay = x.len() as f64 / sr.max(1) as f64;
        return (giay > 0.05).then_some((giay, sr, 1));
    }
    let p = tam_dir.join(format!("p_{id}.{duoi}"));
    std::fs::write(&p, bytes).ok()?;
    let kq = do_thong_tin(&p);
    let _ = std::fs::remove_file(&p);
    kq
}

/// Quét file âm thanh (`.wav`, `.ogg`, `.mp3`, `.flac`, `.opus`, `.wem`, và UE4 SoundWave `.uexp`) từ trong các gói `.pak` Unreal.
pub fn quet_unreal_pak(
    thu_muc: &Path,
    lv: &Path,
    bao: &(dyn Fn(&str) + Sync),
    dung: &AtomicBool,
) -> Result<KetQuaQuetPak> {
    let Some(paks) = super::unreal::nhan_dang(thu_muc) else {
        bail!("không thấy file .pak nào trong thư mục game");
    };
    let khoa_chu = super::unreal::doc_khoa_aes_luu(thu_muc);
    let khoa_aes = super::unreal_pak::doc_khoa_aes(&khoa_chu)?;

    let mut pak_doc: Vec<Option<super::unreal_pak::Pak>> = Vec::new();
    let mut pak_rels: Vec<String> = Vec::new();
    let mut pak_loi: Vec<String> = Vec::new();
    let mut am: BTreeMap<String, (usize, super::unreal_pak::MucPak)> = BTreeMap::new();
    let mut uexp_thoai: BTreeMap<String, (usize, super::unreal_pak::MucPak)> = BTreeMap::new();
    let mut uexp_am: BTreeMap<String, (usize, super::unreal_pak::MucPak)> = BTreeMap::new();
    let mut uasset_co: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut tong_file = 0usize;
    let mut so_bnk = 0usize;
    let mut so_uexp_am = 0usize;
    let mut vi_du: Vec<String> = Vec::new();
    let mut meta: Option<MetaPakUnreal> = None;

    for (i, p) in paks.iter().enumerate() {
        let ten_f = p.file_name().unwrap_or_default().to_string_lossy();
        if ten_f.eq_ignore_ascii_case(TEN_MOD_UNREAL)
            || ten_f.eq_ignore_ascii_case(super::unreal::TEN_MOD)
        {
            pak_doc.push(None);
            pak_rels.push(String::new());
            continue;
        }
        bao(&format!("Đọc chỉ mục {ten_f} ({}/{})...", i + 1, paks.len()));
        let rel_pak = p
            .strip_prefix(thu_muc)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        pak_rels.push(rel_pak);
        match super::unreal_pak::Pak::mo_voi_khoa(p, khoa_aes) {
            Ok(pak) => {
                if meta.is_none() {
                    meta = Some(MetaPakUnreal {
                        thu_muc_paks: p.parent().unwrap_or(thu_muc).to_path_buf(),
                        phien_ban_pak: pak.phien_ban,
                        so_ten_nen: pak.so_ten_nen,
                    });
                }
                tong_file += pak.tep.len();
                for m in &pak.tep {
                    let k = pak
                        .day_du(m)
                        .replace('\\', "/")
                        .trim_start_matches("../")
                        .trim_start_matches('/')
                        .to_string();
                    let thap = k.to_lowercase();
                    // Bỏ qua các bản lồng tiếng ngôn ngữ khác (/l10n/fr/, /l10n/de/, /l10n/ru/...) để tránh nhân 6 lần số file
                    if la_l10n_khong_phai_anh(&thap) {
                        continue;
                    }
                    if duoi_pak_hop_le(&thap) {
                        am.insert(k, (i, m.clone()));
                    } else if thap.ends_with(".uasset") {
                        uasset_co.insert(thap);
                    } else if thap.ends_with(".bnk") {
                        so_bnk += 1;
                        if vi_du.len() < 3 {
                            vi_du.push(k);
                        }
                    } else if la_uexp_thoai(&thap) {
                        so_uexp_am += 1;
                        if vi_du.len() < 3 {
                            vi_du.push(k.clone());
                        }
                        uexp_thoai.insert(k, (i, m.clone()));
                    } else if la_uexp_am_thanh(&thap) {
                        so_uexp_am += 1;
                        if vi_du.len() < 3 {
                            vi_du.push(k.clone());
                        }
                        uexp_am.insert(k, (i, m.clone()));
                    }
                }
                pak_doc.push(Some(pak));
            }
            Err(e) => {
                pak_loi.push(format!("{ten_f}: {e:#}"));
                pak_doc.push(None);
            }
        }
    }

    if am.is_empty() {
        let nguon_uexp = if !uexp_thoai.is_empty() {
            uexp_thoai
        } else {
            uexp_am
        };
        for (k, v) in nguon_uexp {
            let ua = format!("{}.uasset", &k[..k.len() - 5]).to_lowercase();
            if uasset_co.contains(&ua) {
                am.insert(k, v);
            }
        }
    }

    if am.is_empty() {
        return Ok(KetQuaQuetPak::KhongCo {
            so_pak: paks.len(),
            tong_file,
            so_bnk,
            so_uexp_am,
            vi_du,
            pak_loi,
        });
    }

    let ds: Vec<(String, usize, super::unreal_pak::MucPak)> = am
        .into_iter()
        .map(|(k, (i, m))| (k, i, m))
        .collect();
    bao(&format!(
        "Đang lọc & đo thời lượng {} ứng viên âm thanh trong .pak...",
        ds.len()
    ));

    let tam = lv.join("tam_quet_pak");
    let _ = std::fs::create_dir_all(&tam);
    let xong = AtomicUsize::new(0);
    let tiep = AtomicUsize::new(0);
    let kq: std::sync::Mutex<Vec<Clip>> = Default::default();
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let idx = tiep.fetch_add(1, Ordering::Relaxed);
                if idx >= ds.len() || dung.load(Ordering::Relaxed) {
                    return;
                }
                let (rel, pi, muc) = &ds[idx];
                if let Some(pak) = &pak_doc[*pi] {
                    if let Ok(bytes) = pak.doc(muc) {
                        if (3_000..40_000_000).contains(&bytes.len()) {
                            if let Some((giay, sr, kenh)) = doc_thong_tin_bytes(rel, &bytes, &tam, idx) {
                                kq.lock().unwrap().push(Clip {
                                    rel: rel.clone(),
                                    giay,
                                    sr,
                                    kenh,
                                    pak: Some(pak_rels[*pi].clone()),
                                    ..Default::default()
                                });
                            }
                        }
                    }
                }
                let n = xong.fetch_add(1, Ordering::Relaxed) + 1;
                if n % 200 == 0 {
                    bao(&format!("Đang đo thời lượng trong .pak: {n}/{}", ds.len()));
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&tam);
    if let Some(m) = meta {
        let _ = std::fs::create_dir_all(lv);
        if let Ok(b) = serde_json::to_vec_pretty(&m) {
            let _ = std::fs::write(lv.join("unreal_pak_meta.json"), b);
        }
    }
    let mut v = kq.into_inner().unwrap();
    v.sort_by(|a, b| a.rel.cmp(&b.rel));
    gan_nguoi_noi(&mut v);
    Ok(KetQuaQuetPak::Co(v))
}

fn stem(rel: &str) -> String {
    let t = rel.rsplit('/').next().unwrap_or(rel);
    t.rsplit_once('.').map(|x| x.0).unwrap_or(t).to_lowercase()
}

/// Tiền tố tên file (trước số / mã): "lara_0123" → "lara".
fn tien_to(s: &str) -> String {
    let t: Vec<&str> = s.split(['_', '-', ' ']).filter(|x| !x.is_empty()).collect();
    let i = t
        .iter()
        .position(|x| x.chars().any(|c| c.is_ascii_digit()))
        .unwrap_or(t.len());
    let k = &t[..i.min(t.len())];
    if k.is_empty() {
        "khac".into()
    } else {
        k.join("_")
    }
}

/// Rút gọn tên nhóm nhân vật từ tên thư mục/file kiểu Unreal (`vo_et_questeventmudtoothmerchant_city` → `mudtoothmerchant`).
fn lam_sach_ten_nguoi(ten: &str) -> String {
    let mut s = ten.trim().to_lowercase();
    for pre in ["vo_et_", "vo_", "et_"] {
        if let Some(rest) = s.strip_prefix(pre) {
            if !rest.is_empty() {
                s = rest.to_string();
            }
        }
    }
    for suf in [
        "_base",
        "_city",
        "_snow",
        "_swamp",
        "_wasteland",
        "_jungle",
        "_earth",
        "_corsus",
        "_rhom",
        "_yaesha",
        "_reisum",
        "_ward13",
        "_dlc",
        "_dlc1",
        "_dlc2",
        "_fight",
        "_recordings",
        "_recording",
        "_dialogue",
        "_dialog",
        "_npc",
    ] {
        if let Some(rest) = s.strip_suffix(suf) {
            if rest.len() >= 3 {
                s = rest.to_string();
            }
        }
    }
    for pre in [
        "questoverworldpoi",
        "questminiboss",
        "questsmalld",
        "questchurch",
        "questevent",
        "questintro",
        "snowbiomedlc",
        "character",
        "quest",
    ] {
        if let Some(rest) = s.strip_prefix(pre) {
            if rest.len() >= 3 {
                s = rest.to_string();
            }
        }
    }
    for suf in ["dialogue", "dialog", "npc", "recordings", "fight"] {
        if let Some(rest) = s.strip_suffix(suf) {
            if rest.len() >= 3 {
                s = rest.to_string();
            }
        }
    }
    let s = s.trim_matches('_').to_string();
    if s.is_empty() {
        ten.to_lowercase()
    } else {
        s
    }
}

/// Người nói: nếu thư mục chứa nhiều tiền tố tên file khác nhau thì theo tiền tố, không thì theo tên thư mục.
fn gan_nguoi_noi(v: &mut [Clip]) {
    let mut theo_thu_muc: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, c) in v.iter().enumerate() {
        let d = c
            .rel
            .rsplit_once('/')
            .map(|x| x.0)
            .unwrap_or("")
            .to_string();
        theo_thu_muc.entry(d).or_default().push(i);
    }
    for (d, ids) in theo_thu_muc {
        let tt: std::collections::HashSet<String> =
            ids.iter().map(|&i| tien_to(&stem(&v[i].rel))).collect();
        let theo_tien_to = tt.len() >= 3 && tt.len() * 2 <= ids.len();
        let ten_d = lam_sach_ten_nguoi(
            d.rsplit('/')
                .next()
                .filter(|x| !x.is_empty())
                .unwrap_or("khac"),
        );
        for i in ids {
            v[i].nguoi = if theo_tien_to {
                lam_sach_ten_nguoi(&tien_to(&stem(&v[i].rel)))
            } else {
                ten_d.clone()
            };
        }
    }
}

/// Ghép câu: khóa chữ ↔ tên file (khớp đúng, hoặc phần đuôi tên file). `chu`: khóa → chữ Anh;
/// `tim_viet`: tra bản dịch của câu Anh.
pub fn ghep_chu(
    clips: &mut [Clip],
    chu: &BTreeMap<String, Vec<(String, String)>>,
    tim_viet: &dyn Fn(&str) -> Option<String>,
) -> usize {
    let mut khoa: HashMap<String, &str> = HashMap::new();
    for ds in chu.values() {
        for (k, en) in ds {
            let kn = k.rsplit(['/', '\\']).next().unwrap_or(k).to_lowercase();
            if en.chars().any(char::is_alphabetic) {
                khoa.entry(kn).or_insert(en.as_str());
            }
        }
    }
    let mut dem = 0;
    for c in clips.iter_mut() {
        let t = stem(&c.rel);
        let phan: Vec<&str> = t.split('_').collect();
        let en = (0..phan.len()).find_map(|j| {
            let duoi = phan[j..].join("_");
            khoa.get(&duoi).copied()
        });
        if let Some(en) = en {
            c.en = Some(en.to_string());
            c.vi = tim_viet(en).filter(|v| v != en && !v.is_empty());
            dem += 1;
        }
    }
    dem
}

fn tim_guid_trong_bytes<'a>(
    data: &[u8],
    khoa_guid: &'a HashMap<String, String>,
) -> Option<&'a str> {
    if data.len() < 32 {
        return None;
    }
    let mut i = 0usize;
    while i + 32 <= data.len() {
        if data[i].is_ascii_hexdigit() {
            let mut j = i;
            while j < data.len() && data[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j - i == 32 {
                if let Ok(s) = std::str::from_utf8(&data[i..j]) {
                    if let Some(en) = khoa_guid.get(&s.to_ascii_uppercase()) {
                        return Some(en.as_str());
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

/// Ghép chữ cho game Unreal `.pak`: đọc `Game.locres` từ `.pak` + tái sử dụng bản dịch sẵn trong
/// `UnrealPak` (khớp theo khóa tên file và GUID 32 ký tự trong `.uexp`), dịch offline câu còn thiếu.
/// Trả về `(số_clip_ghép_được_chữ_Anh, số_clip_có_tiếng_Việt, tổng_số_câu_trong_locres)`.
pub fn ghep_chu_unreal(
    game: &Path,
    ten_game: &str,
    clips: &mut [Clip],
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
    bc: &dyn super::viec_dich::BaoCao,
) -> Result<(usize, usize, usize)> {
    let mut up = super::unreal::UnrealPak::nap(game, ten_game, bao)?;
    let ds_locres = up.khoa_va_chu();
    let tong_locres = ds_locres.len();
    if ds_locres.is_empty() {
        return Ok((0, 0, 0));
    }

    let mut khoa_ten: HashMap<String, String> = HashMap::new();
    let mut khoa_guid: HashMap<String, String> = HashMap::new();
    for (ns, k, en) in &ds_locres {
        let k_low = k.rsplit(['/', '\\']).next().unwrap_or(k).to_lowercase();
        if !k_low.is_empty() {
            khoa_ten.entry(k_low.clone()).or_insert_with(|| en.clone());
        }
        if !ns.is_empty() && !k_low.is_empty() {
            let ns_k = format!("{}_{}", ns.to_lowercase(), k_low);
            khoa_ten.entry(ns_k).or_insert_with(|| en.clone());
        }
        if k.len() == 32 && k.bytes().all(|b| b.is_ascii_hexdigit()) {
            khoa_guid
                .entry(k.to_ascii_uppercase())
                .or_insert_with(|| en.clone());
        }
    }

    bao(&format!(
        "Đang ghép {} file âm thanh với {tong_locres} câu trong .locres...",
        clips.len()
    ));

    // Bước 1: khớp theo tên file / hậu tố tên file
    for c in clips.iter_mut() {
        if c.en.is_some() {
            continue;
        }
        let t = stem(&c.rel);
        let phan: Vec<&str> = t.split('_').collect();
        let en = (0..phan.len()).find_map(|j| {
            let duoi = phan[j..].join("_");
            khoa_ten.get(&duoi).cloned()
        });
        if let Some(en) = en {
            c.en = Some(en);
        }
    }

    // Bước 2: với các clip `.uexp` chưa khớp, kiểm tra GUID 32 ký tự trong phần đầu/cuối `.uexp`
    let chua_khop = clips
        .iter()
        .filter(|c| c.en.is_none() && c.pak.is_some() && c.rel.to_lowercase().ends_with(".uexp"))
        .count();
    if !khoa_guid.is_empty() && chua_khop > 0 {
        let khoa_chu = super::unreal::doc_khoa_aes_luu(game);
        let khoa_aes = super::unreal_pak::doc_khoa_aes(&khoa_chu).ok().flatten();
        let mut pak_mo: HashMap<String, Option<(super::unreal_pak::Pak, HashMap<String, usize>)>> =
            HashMap::new();
        let mut da_quet = 0usize;
        for c in clips.iter_mut() {
            if dung.load(Ordering::Relaxed) {
                break;
            }
            if c.en.is_some() || !c.rel.to_lowercase().ends_with(".uexp") {
                continue;
            }
            let Some(pak_rel) = c.pak.as_deref() else {
                continue;
            };
            da_quet += 1;
            if da_quet % 200 == 0 {
                bao(&format!(
                    "Đang dò khóa phụ đề trong .uexp ({da_quet}/{chua_khop})..."
                ));
            }
            let pak_opt = pak_mo.entry(pak_rel.to_string()).or_insert_with(|| {
                let pak = super::unreal_pak::Pak::mo_voi_khoa(&game.join(pak_rel), khoa_aes).ok()?;
                let mut idx: HashMap<String, usize> = HashMap::with_capacity(pak.tep.len());
                for (i, m) in pak.tep.iter().enumerate() {
                    let d = pak
                        .day_du(m)
                        .replace('\\', "/")
                        .trim_start_matches("../")
                        .trim_start_matches('/')
                        .to_lowercase();
                    idx.insert(d, i);
                }
                Some((pak, idx))
            });
            let Some((pak, idx)) = pak_opt.as_ref() else {
                continue;
            };
            let Some(&mi) = idx.get(&c.rel.to_lowercase()) else {
                continue;
            };
            let Ok(bytes) = pak.doc(&pak.tep[mi]) else {
                continue;
            };
            // Chỉ quét phần metadata ngoài luồng OggS để tránh tốn thời gian
            let ogg_pos = bytes
                .windows(4)
                .position(|w| w == b"OggS")
                .unwrap_or(bytes.len());
            let dau = &bytes[..ogg_pos.min(8192)];
            let en = tim_guid_trong_bytes(dau, &khoa_guid).or_else(|| {
                if bytes.len() > 4096 {
                    tim_guid_trong_bytes(&bytes[bytes.len() - 4096..], &khoa_guid)
                } else {
                    None
                }
            });
            if let Some(en) = en {
                c.en = Some(en.to_string());
            }
        }
    }

    // Bước 2b: quét các asset hội thoại (EventTree / Dialog / DialogueWave / DataTable) trong .pak
    // để nối SoundWave được import trong .uasset với GUID Game.locres trong .uexp
    let chua_khop_stems: std::collections::HashSet<String> = clips
        .iter()
        .filter(|c| c.en.is_none())
        .map(|c| stem(&c.rel))
        .collect();
    if !khoa_guid.is_empty() && !chua_khop_stems.is_empty() && !dung.load(Ordering::Relaxed) {
        if let Some(paks) = super::unreal::nhan_dang(game) {
            let khoa_chu = super::unreal::doc_khoa_aes_luu(game);
            let khoa_aes = super::unreal_pak::doc_khoa_aes(&khoa_chu).ok().flatten();
            let mut khop_dialog: HashMap<String, String> = HashMap::new();
            let bo_qua_duong = [
                "/textures/",
                "/texture/",
                "/materials/",
                "/material/",
                "/meshes/",
                "/mesh/",
                "/animations/",
                "/anim/",
                "/vfx/",
                "/fx/",
                "/particles/",
                "/sfx/",
                "/music/",
                "/ui/icons/",
                "/icons/",
            ];
            let uu_tien_duong = [
                "dialog",
                "eventtree",
                "et_",
                "/et/",
                "quest",
                "conversation",
                "talk",
                "narrative",
                "story",
                "subtitle",
                "speech",
                "vo_",
                "voice",
                "datatable",
                "dt_",
            ];
            for (pi, pak_path) in paks.iter().enumerate() {
                if dung.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(pak) = super::unreal_pak::Pak::mo_voi_khoa(pak_path, khoa_aes) else {
                    continue;
                };
                let mut uexp_idx: HashMap<String, usize> = HashMap::new();
                let mut ung_vien_uu_tien: Vec<(usize, usize)> = Vec::new();
                let mut ung_vien_phu: Vec<(usize, usize)> = Vec::new();
                for (i, m) in pak.tep.iter().enumerate() {
                    let d = pak
                        .day_du(m)
                        .replace('\\', "/")
                        .trim_start_matches("../")
                        .trim_start_matches('/')
                        .to_lowercase();
                    if let Some(goc) = d.strip_suffix(".uexp") {
                        uexp_idx.insert(goc.to_string(), i);
                    }
                }
                for (i, m) in pak.tep.iter().enumerate() {
                    let d = pak
                        .day_du(m)
                        .replace('\\', "/")
                        .trim_start_matches("../")
                        .trim_start_matches('/')
                        .to_lowercase();
                    let Some(goc) = d.strip_suffix(".uasset") else {
                        continue;
                    };
                    let Some(&ui) = uexp_idx.get(goc) else {
                        continue;
                    };
                    // Bỏ qua chính các file SoundWave và các thư mục đồ họa/hiệu ứng
                    let st = stem(&d);
                    if chua_khop_stems.contains(&st)
                        || bo_qua_duong.iter().any(|k| d.contains(k))
                    {
                        continue;
                    }
                    if uu_tien_duong.iter().any(|k| d.contains(k)) {
                        ung_vien_uu_tien.push((i, ui));
                    } else {
                        ung_vien_phu.push((i, ui));
                    }
                }

                let tong_uu = ung_vien_uu_tien.len();
                let mut da_doc = 0usize;
                for &(ai, ui) in &ung_vien_uu_tien {
                    if dung.load(Ordering::Relaxed) {
                        break;
                    }
                    da_doc += 1;
                    if da_doc % 100 == 0 || da_doc == 1 {
                        bao(&format!(
                            "Đang dò hội thoại EventTree/Dialog gói {}/{} ({da_doc}/{tong_uu}, khớp {})...",
                            pi + 1,
                            paks.len(),
                            khop_dialog.len()
                        ));
                    }
                    let Ok(ua) = pak.doc(&pak.tep[ai]) else {
                        continue;
                    };
                    if viet_hoa_core::unreal_dialogue::tim_import_am_thanh(&ua, &chua_khop_stems)
                        .is_empty()
                    {
                        continue;
                    }
                    let Ok(uexp) = pak.doc(&pak.tep[ui]) else {
                        continue;
                    };
                    for (st, en) in viet_hoa_core::unreal_dialogue::khop_uasset_uexp(
                        &ua,
                        &uexp,
                        &chua_khop_stems,
                        &khoa_guid,
                    ) {
                        khop_dialog.entry(st).or_insert(en);
                    }
                }

                // Nếu nhóm ưu tiên chưa khớp được gì, quét thêm nhóm phụ (tối đa 6000 asset)
                if khop_dialog.is_empty() && !ung_vien_phu.is_empty() && !dung.load(Ordering::Relaxed)
                {
                    let gioi_han = ung_vien_phu.len().min(6000);
                    for (k, &(ai, ui)) in ung_vien_phu.iter().take(gioi_han).enumerate() {
                        if dung.load(Ordering::Relaxed) {
                            break;
                        }
                        if k % 250 == 0 {
                            bao(&format!(
                                "Đang dò mở rộng asset gói {}/{} ({}/{gioi_han}, khớp {})...",
                                pi + 1,
                                paks.len(),
                                k + 1,
                                khop_dialog.len()
                            ));
                        }
                        let Ok(ua) = pak.doc(&pak.tep[ai]) else {
                            continue;
                        };
                        if viet_hoa_core::unreal_dialogue::tim_import_am_thanh(
                            &ua,
                            &chua_khop_stems,
                        )
                        .is_empty()
                        {
                            continue;
                        }
                        let Ok(uexp) = pak.doc(&pak.tep[ui]) else {
                            continue;
                        };
                        for (st, en) in viet_hoa_core::unreal_dialogue::khop_uasset_uexp(
                            &ua,
                            &uexp,
                            &chua_khop_stems,
                            &khoa_guid,
                        ) {
                            khop_dialog.entry(st).or_insert(en);
                        }
                    }
                }
            }

            if !khop_dialog.is_empty() {
                for c in clips.iter_mut() {
                    if c.en.is_none() {
                        if let Some(en) = khop_dialog.get(&stem(&c.rel)) {
                            c.en = Some(en.clone());
                        }
                    }
                }
            }
        }
    }

    // Bước 3: tra bản dịch đã có trong UnrealPak.viec, dịch offline câu còn thiếu
    let mut thieu_set = std::collections::BTreeSet::new();
    for c in clips.iter_mut() {
        if let Some(en) = c.en.as_deref() {
            if let Some(vi) = up.viec.tim(en).filter(|v| v != en && !v.is_empty()) {
                c.vi = Some(vi);
            } else {
                thieu_set.insert(en.to_string());
            }
        }
    }
    if !thieu_set.is_empty() && !dung.load(Ordering::Relaxed) {
        let thieu: Vec<String> = thieu_set.into_iter().collect();
        let _ = up.viec.chay_offline(thieu, bc);
        for c in clips.iter_mut() {
            if c.vi.is_none() {
                if let Some(en) = c.en.as_deref() {
                    c.vi = up.viec.tim(en).filter(|v| v != en && !v.is_empty());
                }
            }
        }
    }

    let co_en = clips.iter().filter(|c| c.en.is_some()).count();
    let co_vi = clips.iter().filter(|c| c.vi.is_some()).count();
    Ok((co_en, co_vi, tong_locres))
}

/// Bảng ghép CSV (người dùng tự sửa trong Excel): tep, nguoi, tieng_anh, tieng_viet.
pub fn xuat_csv(clips: &[Clip], p: &Path) -> Result<usize> {
    let mut w = csv::Writer::from_path(p)?;
    w.write_record(["tep", "nguoi", "giay", "tieng_anh", "tieng_viet"])?;
    for c in clips {
        w.write_record([
            &c.rel,
            &c.nguoi,
            &format!("{:.2}", c.giay),
            c.en.as_deref().unwrap_or(""),
            c.vi.as_deref().unwrap_or(""),
        ])?;
    }
    w.flush()?;
    Ok(clips.len())
}

pub fn nap_csv(clips: &mut [Clip], p: &Path) -> Result<usize> {
    let mut r = csv::ReaderBuilder::new().flexible(true).from_path(p)?;
    let theo_rel: HashMap<String, usize> = clips
        .iter()
        .enumerate()
        .map(|(i, c)| (c.rel.clone(), i))
        .collect();
    let mut dem = 0;
    for b in r.records().flatten() {
        let (Some(rel), Some(i)) = (b.get(0), b.get(0).and_then(|r| theo_rel.get(r))) else {
            continue;
        };
        let _ = rel;
        let c = &mut clips[*i];
        if let Some(n) = b.get(1).filter(|x| !x.trim().is_empty()) {
            c.nguoi = n.trim().to_lowercase();
        }
        c.en = b.get(3).filter(|x| !x.trim().is_empty()).map(String::from);
        c.vi = b.get(4).filter(|x| !x.trim().is_empty()).map(String::from);
        dem += 1;
    }
    Ok(dem)
}

/// Giải mã đoạn file âm thanh → WAV 48 kHz mono (f32).
fn giai_ma(p: &Path, tam: &Path) -> Option<Vec<f32>> {
    let ra = tam.join("dec.wav");
    let _ = std::fs::remove_file(&ra);
    let mut c = Command::new(ffmpeg_bin("ffmpeg.exe"));
    an(&mut c)
        .args(["-y", "-v", "error", "-i"])
        .arg(p)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-c:a", "pcm_s16le"])
        .arg(&ra)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if !c.status().ok()?.success() {
        return None;
    }
    wwise::doc_wav(&std::fs::read(&ra).ok()?).ok().map(|x| x.0)
}

fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        0.0
    } else {
        (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }
}

fn giai_ma_clip(game: &Path, c: &Clip, tam: &Path, khoa_aes: Option<[u8; 32]>) -> Option<Vec<f32>> {
    if let Some(pak_rel) = &c.pak {
        let pak = super::unreal_pak::Pak::mo_voi_khoa(&game.join(pak_rel), khoa_aes).ok()?;
        let muc = pak.tep.iter().find(|m| {
            pak.day_du(m)
                .replace('\\', "/")
                .trim_start_matches("../")
                .trim_start_matches('/')
                == c.rel
        })?;
        let bytes = pak.doc(muc).ok()?;
        let duoi = c.rel.rsplit('.').next().unwrap_or("wav").to_ascii_lowercase();
        if duoi == "uexp" {
            let ogg = viet_hoa_core::unreal_soundwave::trich_ogg(&bytes)?;
            let p = tam.join("goc_sw.ogg");
            std::fs::write(&p, ogg).ok()?;
            return giai_ma(&p, tam);
        }
        if duoi == "wem" {
            let (x, sr) = super::wem_giai_ma::giai_ma(&bytes).ok()?;
            let p = tam.join("goc_wem.wav");
            wwise::ghi_wav16(&p, &x, sr).ok()?;
            return giai_ma(&p, tam);
        }
        let p = tam.join(format!("goc.{duoi}"));
        std::fs::write(&p, &bytes).ok()?;
        return giai_ma(&p, tam);
    }
    giai_ma(&game.join(&c.rel), tam)
}

/// Mã hóa WAV → OGG Vorbis rồi vá cặp `(.uasset, .uexp)` SoundWave gốc từ `.pak` vào `ra_dir`.
fn ma_hoa_soundwave(
    game: &Path,
    wav: &Path,
    c: &Clip,
    ra_dir: &Path,
    tang_db: f64,
    khoa_aes: Option<[u8; 32]>,
) -> bool {
    let Some(pak_rel) = &c.pak else {
        return false;
    };
    let ra_uexp = ra_dir.join(&c.rel);
    if let Some(cha) = ra_uexp.parent() {
        let _ = std::fs::create_dir_all(cha);
    }
    let ogg_tam = ra_uexp.with_extension("ogg.tam.ogg");
    let mut l = Command::new(ffmpeg_bin("ffmpeg.exe"));
    an(&mut l).args(["-y", "-v", "error", "-i"]).arg(wav);
    if let Some(f) = crate::am_luong::loc_ffmpeg(tang_db) {
        l.args(["-af", &f]);
    }
    l.args([
        "-ar",
        &c.sr.to_string(),
        "-ac",
        &c.kenh.clamp(1, 2).to_string(),
        "-c:a",
        "libvorbis",
        "-q:a",
        "5",
    ])
    .arg(&ogg_tam)
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    if !l.status().is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_file(&ogg_tam);
        return false;
    }
    let Ok(ogg_moi) = std::fs::read(&ogg_tam) else {
        let _ = std::fs::remove_file(&ogg_tam);
        return false;
    };
    let _ = std::fs::remove_file(&ogg_tam);

    let Ok(pak) = super::unreal_pak::Pak::mo_voi_khoa(&game.join(pak_rel), khoa_aes) else {
        return false;
    };
    let tim_muc = |duong: &str| {
        pak.tep.iter().find(|m| {
            pak.day_du(m)
                .replace('\\', "/")
                .trim_start_matches("../")
                .trim_start_matches('/')
                .eq_ignore_ascii_case(duong)
        })
    };
    let rel_uasset = format!("{}.uasset", &c.rel[..c.rel.len().saturating_sub(5)]);
    let (Some(m_uexp), Some(m_uasset)) = (tim_muc(&c.rel), tim_muc(&rel_uasset)) else {
        return false;
    };
    let (Ok(uexp_goc), Ok(uasset_goc)) = (pak.doc(m_uexp), pak.doc(m_uasset)) else {
        return false;
    };
    let Ok((uasset_moi, uexp_moi)) =
        viet_hoa_core::unreal_soundwave::thay_ogg_soundwave(&uasset_goc, &uexp_goc, &ogg_moi)
    else {
        return false;
    };
    std::fs::write(&ra_uexp, &uexp_moi).is_ok()
        && std::fs::write(ra_dir.join(&rel_uasset), &uasset_moi).is_ok()
}

/// Giọng mẫu ~9–15 giây ghép từ chính các câu gốc của người nói (3–9 s trước, rồi 1,2–3 s / 9–14 s).
fn mau_tu_goc(game: &Path, cau: &[&Clip], ra: &Path, tam: &Path) -> Result<bool> {
    std::fs::create_dir_all(tam)?;
    let khoa_aes = super::unreal_pak::doc_khoa_aes(&super::unreal::doc_khoa_aes_luu(game))
        .unwrap_or(None);
    let mut uu: Vec<&&Clip> = cau
        .iter()
        .filter(|c| (3.0..=9.0).contains(&c.giay))
        .collect();
    uu.sort_by(|a, b| b.giay.total_cmp(&a.giay));
    let mut phu: Vec<&&Clip> = cau
        .iter()
        .filter(|c| (1.2..3.0).contains(&c.giay) || (9.0 < c.giay && c.giay <= 14.0))
        .collect();
    phu.sort_by(|a, b| b.giay.total_cmp(&a.giay));
    uu.extend(phu);
    let (mut y, mut tong) = (Vec::<f32>::new(), 0.0);
    for c in uu.into_iter().take(16) {
        let Some(x) = giai_ma_clip(game, c, tam, khoa_aes) else {
            continue;
        };
        if x.len() < 48000 || rms(&x) < 0.01 {
            continue;
        }
        tong += x.len() as f64 / 48000.0;
        y.extend(x);
        y.extend(vec![0f32; 14400]);
        if tong >= 9.0 {
            break;
        }
    }
    let _ = std::fs::remove_dir_all(tam);
    if y.is_empty() {
        return Ok(false);
    }
    y.truncate(15 * 48000);
    wwise::ghi_wav16(ra, &y, 48000)?;
    Ok(true)
}

/// Mã hóa WAV về đúng định dạng / tần số / số kênh của file gốc.
fn ma_hoa_lai(wav: &Path, c: &Clip, ra: &Path, tang_db: f64) -> bool {
    let duoi = c.rel.rsplit('.').next().unwrap_or("wav").to_lowercase();
    let codec: &[&str] = match duoi.as_str() {
        "ogg" => &["-c:a", "libvorbis", "-q:a", "5"],
        "mp3" => &["-c:a", "libmp3lame", "-q:a", "2"],
        "flac" => &["-c:a", "flac"],
        "opus" => &["-c:a", "libopus", "-b:a", "96k"],
        _ => &["-c:a", "pcm_s16le"],
    };
    if let Some(cha) = ra.parent() {
        let _ = std::fs::create_dir_all(cha);
    }
    let tam = ra.with_extension(format!("{duoi}.tam.{duoi}"));
    let mut l = Command::new(ffmpeg_bin("ffmpeg.exe"));
    an(&mut l).args(["-y", "-v", "error", "-i"]).arg(wav);
    if let Some(f) = crate::am_luong::loc_ffmpeg(tang_db) {
        l.args(["-af", &f]);
    }
    l.args([
        "-ar",
        &c.sr.to_string(),
        "-ac",
        &c.kenh.clamp(1, 2).to_string(),
    ])
    .args(codec)
    .arg(&tam)
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    let ok = l.status().is_ok_and(|s| s.success());
    ok && std::fs::rename(&tam, ra).is_ok()
}

/// Thư mục làm việc / đầu ra của một game: `<lv>\Chung\<tên>`.
pub fn thu_muc_lv(lv_goc: &Path, ten_game: &str) -> PathBuf {
    let ten: String = ten_game
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    lv_goc.join("Chung").join(ten)
}

pub struct KetQua {
    pub da_lam: usize,
    pub nguoi: usize,
    pub thieu_mau: Vec<String>,
}

/// Lồng tiếng các clip đã có bản dịch. `gan`: người nói → file giọng trong kho giọng (không có → nhái giọng gốc).
/// File mới ghi vào `<lv>\LongTieng\<đường dẫn tương đối>`. `tang_db`: tăng/giảm âm lượng tiếng lồng
/// (đổi mức thì mã hóa lại hết, không đọc lại). → None nếu bị dừng.
#[allow(clippy::too_many_arguments)]
pub fn long_tieng(
    game: &Path,
    lv: &Path,
    clips: &[Clip],
    gan: &HashMap<String, PathBuf>,
    tang_db: f64,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
    tien_do: &(dyn Fn(usize, usize, &str) + Sync),
) -> Result<Option<KetQua>> {
    if gv::tim_vieneu().is_none() {
        bail!("không tìm thấy app VieNeu (bản tăng tốc GPU) – mở VieNeu, cài 'GPU' rồi thử lại");
    }
    if !ffmpeg_bin("ffmpeg.exe").is_file() {
        bail!("thiếu ffmpeg trong cong_cu");
    }
    let can: Vec<&Clip> = clips
        .iter()
        .filter(|c| c.vi.as_deref().is_some_and(|v| !lam_sach_loi(v).is_empty()))
        .collect();
    if can.is_empty() {
        bail!("chưa có câu thoại nào được ghép chữ + dịch – ghép chữ (hoặc nạp CSV) trước");
    }
    let mut theo_nguoi: BTreeMap<String, Vec<&Clip>> = BTreeMap::new();
    for c in &can {
        theo_nguoi.entry(c.nguoi.clone()).or_default().push(c);
    }
    let tam = lv.join("tam");
    let mut viec = Vec::new();
    let mut thieu = Vec::new();
    let mut ds_nguoi: Vec<(&String, &Vec<&Clip>)> = theo_nguoi.iter().collect();
    ds_nguoi.sort_by_key(|(_, d)| std::cmp::Reverse(d.len()));
    for (i, (ng, ds)) in ds_nguoi.iter().enumerate() {
        bao(&format!(
            "Bước 1/3: giọng mẫu {}/{}: {ng}",
            i + 1,
            ds_nguoi.len()
        ));
        let thu = lv.join("giong").join(ng.as_str());
        std::fs::create_dir_all(&thu)?;
        let mau = thu.join("mau.wav");
        if let Some(k) = gan.get(ng.as_str()).filter(|p| p.is_file()) {
            std::fs::copy(k, &mau)?;
        } else if !mau.is_file() {
            // nhái giọng gốc của chính người nói này (chọn từ mọi clip có thời lượng hợp lý)
            let moi: Vec<&Clip> = clips.iter().filter(|c| &c.nguoi == *ng).collect();
            if !mau_tu_goc(game, &moi, &mau, &tam.join("mau"))? {
                thieu.push(ng.to_string());
                continue;
            }
        }
        let r = std::fs::read(&mau)
            .ok()
            .and_then(|b| wwise::doc_wav(&b).ok())
            .map(|(x, _)| rms(&x))
            .filter(|r| *r > 0.0)
            .unwrap_or(0.08);
        viec.push(gv::Nhom {
            ten: ng.to_string(),
            mau,
            ra: thu.join("wav"),
            rms: r.clamp(0.03, 0.2),
            ds: ds
                .iter()
                .map(|c| {
                    (
                        id_clip(&c.rel),
                        phien_am::doc_duoc(&lam_sach_loi(c.vi.as_deref().unwrap_or(""))),
                        (c.giay * 1000.0).round() / 1000.0,
                    )
                })
                .collect(),
        });
        if dung.load(Ordering::Relaxed) {
            return Ok(None);
        }
    }
    if !viec.is_empty()
        && !gv::chay(&viec, &tam, 1.4, dung, &|a, b, s| {
            tien_do(a, b, &format!("Bước 2/3: VieNeu đã đọc{s}"))
        })?
    {
        return Ok(None);
    }
    bao("Bước 3/3: mã hóa lại đúng định dạng gốc...");
    let ra_dir = lv.join("LongTieng");
    // âm lượng đổi so với lần trước → mã hóa lại mọi file (giọng đã đọc giữ nguyên)
    let dau_am = lv.join("am_luong_da_dung.txt");
    let muc_am = format!("{}", tang_db.round() as i64);
    let doi_am = std::fs::read_to_string(&dau_am)
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "0".into())
        != muc_am;
    let mut viec_ff: Vec<(&Clip, PathBuf)> = Vec::new();
    let mut viec_wem: Vec<(&Clip, PathBuf)> = Vec::new();
    for v in &viec {
        for d in &v.ds {
            let wav = v.ra.join(format!("{}.wav", d.0));
            if let Some(c) = can.iter().find(|c| id_clip(&c.rel) == d.0) {
                if wav.is_file() {
                    if c.rel.to_ascii_lowercase().ends_with(".wem") {
                        viec_wem.push((c, wav));
                    } else {
                        viec_ff.push((c, wav));
                    }
                }
            }
        }
    }
    let xong = AtomicUsize::new(0);
    if !viec_wem.is_empty() {
        let ww = wwise::tim_wwise_console()
            .ok_or_else(|| anyhow!("Game dùng âm thanh Wwise (.wem) — cần cài Wwise để mã hóa lại .wem"))?;
        let muc_wem: Vec<(String, PathBuf)> = viec_wem
            .iter()
            .map(|(c, w)| (id_clip(&c.rel), w.clone()))
            .collect();
        let wem_ra = lv.join("wem_tam");
        let wem_map = wwise::ma_hoa(
            &muc_wem,
            &ww,
            &wem_ra,
            &tam.join("wwise"),
            tang_db,
            100,
            &lv.join("wwise.log"),
            dung,
            &|s| bao(s),
        )?;
        for (c, _) in &viec_wem {
            if let Some(p) = wem_map.get(&id_clip(&c.rel)) {
                let dich = ra_dir.join(&c.rel);
                if let Some(cha) = dich.parent() {
                    let _ = std::fs::create_dir_all(cha);
                }
                if std::fs::copy(p, &dich).is_ok() {
                    xong.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
    let khoa_aes = super::unreal_pak::doc_khoa_aes(&super::unreal::doc_khoa_aes_luu(game))
        .unwrap_or(None);
    let tiep = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let i = tiep.fetch_add(1, Ordering::Relaxed);
                if i >= viec_ff.len() || dung.load(Ordering::Relaxed) {
                    return;
                }
                let (c, wav) = &viec_ff[i];
                let ra = ra_dir.join(&c.rel);
                let moi = !doi_am
                    && ra.is_file()
                    && ra.metadata().and_then(|m| m.modified()).ok()
                        >= wav.metadata().and_then(|m| m.modified()).ok();
                let ok = if moi {
                    true
                } else if c.rel.to_ascii_lowercase().ends_with(".uexp") {
                    ma_hoa_soundwave(game, wav, c, &ra_dir, tang_db, khoa_aes)
                } else {
                    ma_hoa_lai(wav, c, &ra, tang_db)
                };
                if ok {
                    let n = xong.fetch_add(1, Ordering::Relaxed) + 1;
                    if n % 200 == 0 {
                        tien_do(n, viec_ff.len() + viec_wem.len(), " (mã hóa)");
                    }
                }
            });
        }
    });
    if dung.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let _ = std::fs::write(&dau_am, &muc_am);
    Ok(Some(KetQua {
        da_lam: xong.load(Ordering::Relaxed),
        nguoi: viec.len(),
        thieu_mau: thieu,
    }))
}

fn doc_meta_pak(lv: &Path) -> Option<MetaPakUnreal> {
    let b = std::fs::read(lv.join("unreal_pak_meta.json")).ok()?;
    serde_json::from_slice(&b).ok()
}

/// Kiểm tra game này cài lồng tiếng bằng gói mod Unreal `.pak`.
pub fn la_goi_unreal_pak(lv: &Path) -> bool {
    doc_meta_pak(lv).is_some()
}

pub fn da_cai(lv: &Path) -> bool {
    if let Some(meta) = doc_meta_pak(lv) {
        return meta.thu_muc_paks.join(TEN_MOD_UNREAL).is_file();
    }
    lv.join("sao_luu_goc").is_dir()
}

/// Chép file lồng tiếng vào game (hoặc đóng mod `pakchunk99-viethoa-voice_P.pak` cho game Unreal). → số file.
pub fn cai(game: &Path, lv: &Path) -> Result<usize> {
    let nguon = lv.join("LongTieng");
    if !nguon.is_dir() {
        bail!("chưa có file lồng tiếng – bấm Lồng tiếng trước");
    }
    if let Some(meta) = doc_meta_pak(lv) {
        let mut g = super::unreal_pak::GhiPak::moi(meta.phien_ban_pak, meta.so_ten_nen)?;
        let mut cho = vec![nguon.clone()];
        let mut n = 0usize;
        while let Some(d) = cho.pop() {
            for e in std::fs::read_dir(&d)?.flatten() {
                let p = e.path();
                if p.is_dir() {
                    cho.push(p);
                    continue;
                }
                let rel = p
                    .strip_prefix(&nguon)
                    .map_err(|e| anyhow!("{e}"))?
                    .to_string_lossy()
                    .replace('\\', "/");
                if la_l10n_khong_phai_anh(&rel.to_lowercase()) {
                    continue;
                }
                g.tep.insert(rel, std::fs::read(&p)?);
                n += 1;
            }
        }
        if n == 0 {
            bail!("chưa có file lồng tiếng nào để đóng gói");
        }
        std::fs::create_dir_all(&meta.thu_muc_paks)?;
        g.ghi(&meta.thu_muc_paks.join(TEN_MOD_UNREAL))?;
        return Ok(n);
    }
    let sao = lv.join("sao_luu_goc");
    let mut cho = vec![nguon.clone()];
    let mut n = 0;
    while let Some(d) = cho.pop() {
        for e in std::fs::read_dir(&d)?.flatten() {
            let p = e.path();
            if p.is_dir() {
                cho.push(p);
                continue;
            }
            let rel = p
                .strip_prefix(&nguon)
                .map_err(|e| anyhow!("{e}"))?
                .to_path_buf();
            let dich = game.join(&rel);
            let s = sao.join(&rel);
            if dich.is_file() && !s.exists() {
                std::fs::create_dir_all(s.parent().unwrap())?;
                std::fs::copy(&dich, &s)?;
            }
            std::fs::create_dir_all(dich.parent().unwrap())?;
            std::fs::copy(&p, &dich)?;
            n += 1;
        }
    }
    Ok(n)
}

/// Trả lại file gốc từ bản sao lưu (hoặc xóa file mod `pakchunk99-viethoa-voice_P.pak` với game Unreal). → số file.
pub fn go(game: &Path, lv: &Path) -> Result<usize> {
    if let Some(meta) = doc_meta_pak(lv) {
        let p = meta.thu_muc_paks.join(TEN_MOD_UNREAL);
        if p.is_file() {
            std::fs::remove_file(&p)?;
            return Ok(1);
        }
        return Ok(0);
    }
    let sao = lv.join("sao_luu_goc");
    if !sao.is_dir() {
        bail!("không có bản sao lưu để trả lại");
    }
    let mut cho = vec![sao.clone()];
    let mut n = 0;
    while let Some(d) = cho.pop() {
        for e in std::fs::read_dir(&d)?.flatten() {
            let p = e.path();
            if p.is_dir() {
                cho.push(p);
                continue;
            }
            let rel = p.strip_prefix(&sao).map_err(|e| anyhow!("{e}"))?;
            std::fs::copy(&p, game.join(rel))?;
            n += 1;
        }
    }
    Ok(n)
}

/// Tự phân loại kho giọng mẫu (tên file + cao độ F0 thật) và đo cao độ F0 giọng gốc từng nhân vật
/// trong game để chia giọng phù hợp giới tính, độ tuổi và ít trùng giọng nhất.
pub fn tu_chia_giong(
    game: &Path,
    lv: &Path,
    clips: &[Clip],
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
) -> Result<HashMap<String, String>> {
    use viet_hoa_core::chia_giong as cg;

    let mut tep_kho = super::clone_giong::liet_ke_chinh();
    if tep_kho.is_empty() {
        tep_kho = super::clone_giong::liet_ke();
    }
    if tep_kho.is_empty() {
        bail!("Kho giọng đang trống — hãy tạo hoặc thêm giọng mẫu ở mục Clone giọng trước");
    }
    let thu_kho = super::clone_giong::kho_giong();
    bao(&format!("Đang đo cao độ {} mẫu trong kho giọng...", tep_kho.len()));
    let mut ho_so_kho = Vec::with_capacity(tep_kho.len());
    for f in &tep_kho {
        if dung.load(Ordering::Relaxed) {
            bail!("đã dừng");
        }
        let f0 = std::fs::read(thu_kho.join(f))
            .ok()
            .and_then(|b| wwise::doc_wav(&b).ok())
            .and_then(|(x, sr)| super::cd_giong::cao_do(&x, sr));
        ho_so_kho.push(cg::phan_loai_giong(f, f0));
    }

    // Gom danh sách nhân vật (ưu tiên người có nhiều câu trước)
    let mut theo_nguoi: HashMap<String, Vec<&Clip>> = HashMap::new();
    for c in clips {
        theo_nguoi.entry(c.nguoi.clone()).or_default().push(c);
    }
    let mut ds_nguoi: Vec<(String, Vec<&Clip>)> = theo_nguoi.into_iter().collect();
    ds_nguoi.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    if ds_nguoi.is_empty() {
        bail!("Chưa có nhân vật nào — hãy bấm Quét file âm thanh trước");
    }

    let khoa_aes = super::unreal_pak::doc_khoa_aes(&super::unreal::doc_khoa_aes_luu(game))
        .unwrap_or(None);
    let tam = lv.join("tam_chia_giong");
    let _ = std::fs::create_dir_all(&tam);

    let mut ho_so_nv = Vec::with_capacity(ds_nguoi.len());
    let tong = ds_nguoi.len();
    for (idx, (ten, cs)) in ds_nguoi.into_iter().enumerate() {
        if dung.load(Ordering::Relaxed) {
            let _ = std::fs::remove_dir_all(&tam);
            bail!("đã dừng");
        }
        if idx % 5 == 0 {
            bao(&format!("Đang phân tích giọng gốc nhân vật ({}/{tong})...", idx + 1));
        }
        // Chọn tối đa 3 clip dài 1.5–9s để đo cao độ F0 giọng thật của nhân vật
        let mut chon: Vec<&Clip> = cs
            .iter()
            .copied()
            .filter(|c| (1.5..=9.0).contains(&c.giay))
            .collect();
        chon.sort_by(|a, b| b.giay.total_cmp(&a.giay));
        if chon.is_empty() {
            chon = cs.into_iter().take(2).collect();
        }
        let mut f0s = Vec::new();
        for c in chon.into_iter().take(3) {
            if let Some(x) = giai_ma_clip(game, c, &tam, khoa_aes) {
                if let Some(hz) = super::cd_giong::cao_do(&x, 48000) {
                    f0s.push(hz);
                }
            }
        }
        f0s.sort_by(|a, b| a.total_cmp(b));
        let f0 = f0s.get(f0s.len() / 2).copied();
        ho_so_nv.push(cg::phan_loai_nhan_vat(&ten, f0));
    }
    let _ = std::fs::remove_dir_all(&tam);

    let kq = cg::chia_giong_tu_dong(&ho_so_kho, &ho_so_nv);
    Ok(kq.into_iter().collect())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn nguoi_noi_va_ghep() {
        let mut v: Vec<Clip> = [
            "vo/lara_001.ogg",
            "vo/lara_002.ogg",
            "vo/roth_001.ogg",
            "vo/roth_002.ogg",
            "vo/sam_001.ogg",
            "vo/sam_002.ogg",
            "vo/jonah_001.ogg",
            "vo/jonah_002.ogg",
            "sfx/boom_1.wav",
        ]
        .iter()
        .map(|r| Clip {
            rel: r.to_string(),
            giay: 2.0,
            sr: 44100,
            kenh: 1,
            ..Default::default()
        })
        .collect();
        gan_nguoi_noi(&mut v);
        assert_eq!(v[0].nguoi, "lara");
        assert_eq!(v[1].nguoi, "lara");
        assert_eq!(v[2].nguoi, "roth");
        assert_eq!(v[8].nguoi, "sfx");
        let mut chu = BTreeMap::new();
        chu.insert(
            "f".to_string(),
            vec![
                ("lara_001".to_string(), "Hello there friend".to_string()),
                ("VO/roth_002".to_string(), "Run now".to_string()),
            ],
        );
        let n = ghep_chu(&mut v, &chu, &|en| Some(format!("VI:{en}")));
        assert_eq!(n, 2);
        assert_eq!(v[0].vi.as_deref(), Some("VI:Hello there friend"));
        assert_eq!(v[3].vi.as_deref(), Some("VI:Run now"));
        assert_eq!(id_clip("a").len(), 12);
    }

    #[test]
    fn csv_khu_hoi() {
        let mut v = vec![Clip {
            rel: "a/b.ogg".into(),
            giay: 1.5,
            nguoi: "x".into(),
            en: Some("Hi, you".into()),
            vi: Some("Chào".into()),
            ..Default::default()
        }];
        let p = std::env::temp_dir().join("vh_lt_chung.csv");
        xuat_csv(&v, &p).unwrap();
        v[0].vi = None;
        v[0].nguoi = "y".into();
        assert_eq!(nap_csv(&mut v, &p).unwrap(), 1);
        assert_eq!(v[0].vi.as_deref(), Some("Chào"));
        assert_eq!(v[0].nguoi, "x");
    }

    /// Cả chuỗi trên game giả (3 file ogg lấy từ giọng VieNeu thử): quét → ghép → lồng tiếng → cài → gỡ.
    /// MAU=<wav giọng nói dài >3s> cargo test --release -- --ignored chuoi_chung_that --nocapture
    #[test]
    #[ignore]
    fn chuoi_chung_that() {
        let mau = PathBuf::from(std::env::var("MAU").unwrap());
        let tm = std::env::temp_dir().join("vh_lt_chung_game");
        let lv = std::env::temp_dir().join("vh_lt_chung_lv");
        let _ = std::fs::remove_dir_all(&tm);
        let _ = std::fs::remove_dir_all(&lv);
        std::fs::create_dir_all(tm.join("vo")).unwrap();
        for i in 1..=3 {
            let mut c = Command::new(ffmpeg_bin("ffmpeg.exe"));
            an(&mut c)
                .args(["-y", "-v", "error", "-i"])
                .arg(&mau)
                .args(["-ar", "44100", "-ac", "1", "-c:a", "libvorbis"])
                .arg(tm.join("vo").join(format!("kliff_00{i}.ogg")));
            assert!(c.status().unwrap().success());
        }
        let dung = AtomicBool::new(false);
        let mut clips = quet(&tm, &|s| println!("{s}"), &dung);
        assert_eq!(clips.len(), 3);
        println!("người nói: {:?}, {:.1}s", clips[0].nguoi, clips[0].giay);
        let mut chu = BTreeMap::new();
        chu.insert(
            "f".to_string(),
            vec![
                (
                    "kliff_001".to_string(),
                    "Hello there, my friend.".to_string(),
                ),
                ("kliff_002".to_string(), "We must leave now!".to_string()),
                (
                    "kliff_003".to_string(),
                    "Be careful of the enemy ahead.".to_string(),
                ),
            ],
        );
        let vi: HashMap<&str, &str> = [
            ("Hello there, my friend.", "Xin chào, bạn của tôi."),
            ("We must leave now!", "Chúng ta phải đi ngay!"),
            (
                "Be careful of the enemy ahead.",
                "Hãy cẩn thận kẻ thù phía trước.",
            ),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            ghep_chu(&mut clips, &chu, &|en| vi.get(en).map(|s| s.to_string())),
            3
        );
        let kq = long_tieng(
            &tm,
            &lv,
            &clips,
            &HashMap::new(),
            3.0,
            &dung,
            &|s| println!("{s}"),
            &|a, b, s| println!("{a}/{b}{s}"),
        )
        .unwrap()
        .unwrap();
        println!(
            "đã làm {} file, {} người, thiếu mẫu {:?}",
            kq.da_lam, kq.nguoi, kq.thieu_mau
        );
        assert_eq!(kq.da_lam, 3);
        let goc: Vec<Vec<u8>> = clips
            .iter()
            .map(|c| std::fs::read(tm.join(&c.rel)).unwrap())
            .collect();
        assert_eq!(cai(&tm, &lv).unwrap(), 3);
        let moi: Vec<Vec<u8>> = clips
            .iter()
            .map(|c| std::fs::read(tm.join(&c.rel)).unwrap())
            .collect();
        assert!(
            goc.iter().zip(&moi).all(|(a, b)| a != b),
            "file phải đổi sau khi cài"
        );
        assert_eq!(&moi[0][..4], b"OggS");
        assert_eq!(go(&tm, &lv).unwrap(), 3);
        let lai: Vec<Vec<u8>> = clips
            .iter()
            .map(|c| std::fs::read(tm.join(&c.rel)).unwrap())
            .collect();
        assert_eq!(goc, lai, "gỡ phải trả lại đúng từng byte");
    }
}

/// Đếm file âm thanh đóng gói (Wwise, FMOD, CRI...) trong thư mục game để báo lý do rõ ràng.
pub fn dem_goi_am_thanh(thu_muc: &Path) -> Vec<(String, usize)> {
    const GOI: [&str; 12] = [
        "wem", "bnk", "bank", "fsb", "pck", "awb", "acb", "xwb", "xsb", "snd", "sdt", "fsp",
    ];
    let mut dem: std::collections::BTreeMap<String, usize> = Default::default();
    let mut cho = vec![thu_muc.to_path_buf()];
    let mut so = 0usize;
    while let Some(d) = cho.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                cho.push(p);
            } else if let Some(x) = p.extension().map(|x| x.to_string_lossy().to_lowercase()) {
                if GOI.contains(&x.as_str()) {
                    *dem.entry(x).or_default() += 1;
                }
            }
            so += 1;
            if so > 400_000 {
                return dem.into_iter().collect();
            }
        }
    }
    dem.into_iter().collect()
}
