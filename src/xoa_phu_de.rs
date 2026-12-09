//! Xóa phụ đề tiếng Anh in sẵn trong hình phim bằng AI: dùng video-subtitle-remover (VSR,
//! github.com/YaoFANGUK/video-subtitle-remover, Apache-2.0). AI tìm chữ trong từng khung hình rồi vẽ
//! lại cảnh phía sau (chế độ STTN, hợp phim người đóng), ra một file phim mới sạch chữ.
//!
//! Cài lần đầu (~4–5 GB, chỉ một lần) vào `cong_cu\vsr`:
//!   python\        Python 3.12 nhúng riêng (không đụng Python của VieNeu / nghe phim)
//!   ma_nguon\      mã nguồn + mô hình VSR (bản cố định `VSR_COMMIT`)
//! Gói Python như Dockerfile của VSR: paddlepaddle 3.0 (dò chữ, CPU), torch 2.7.0 + torchvision
//! 0.22.0 bản CUDA 12.6 (vẽ lại, card NVIDIA), rồi requirements.txt.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, bail, Result};

use crate::duong_dan;

/// Bản mã nguồn VSR đã thử (cố định để không bị đổi bất ngờ).
const VSR_COMMIT: &str = "e109b9ddc1d0e8f153199dfa05c1d767546906d8";
const PY_ZIP: &str = "https://www.python.org/ftp/python/3.12.10/python-3.12.10-embed-amd64.zip";
const GET_PIP: &str = "https://bootstrap.pypa.io/get-pip.py";

pub fn thu_muc() -> PathBuf {
    duong_dan::cong_cu().join("vsr")
}

fn python() -> PathBuf {
    thu_muc().join("python").join("python.exe")
}

fn ma_nguon() -> PathBuf {
    thu_muc().join("ma_nguon")
}

fn dau_xong() -> PathBuf {
    thu_muc().join(format!(".xong_{}", &VSR_COMMIT[..8]))
}

/// Đã cài xong công cụ xóa phụ đề chưa.
pub fn da_cai() -> bool {
    dau_xong().is_file()
        && python().is_file()
        && ma_nguon().join("backend").join("main.py").is_file()
}

fn an(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Tải `url` về `dich` (ghi qua file .part), báo tiến độ theo MB.
fn tai(url: &str, dich: &Path, ten: &str, dung: &AtomicBool, bao: &dyn Fn(&str)) -> Result<()> {
    if dich.is_file() {
        return Ok(());
    }
    let part = dich.with_extension("part");
    let res = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(30))
        .timeout_read(std::time::Duration::from_secs(120))
        .build()
        .get(url)
        .set("User-Agent", "VietHoa")
        .call()?;
    let tong: u64 = res
        .header("Content-Length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut doc = res.into_reader();
    let mut f = std::fs::File::create(&part)?;
    let mut buf = vec![0u8; 1 << 16];
    let (mut da, mut lan_bao) = (0u64, 0u64);
    loop {
        if dung.load(Ordering::Relaxed) {
            drop(f);
            let _ = std::fs::remove_file(&part);
            bail!("đã dừng");
        }
        let n = doc.read(&mut buf)?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n])?;
        da += n as u64;
        if da - lan_bao > 8 << 20 {
            lan_bao = da;
            bao(&if tong > 0 {
                format!("Đang tải {ten}: {} / {} MB", da >> 20, tong >> 20)
            } else {
                format!("Đang tải {ten}: {} MB", da >> 20)
            });
        }
    }
    f.flush()?;
    drop(f);
    if tong > 0 && da != tong {
        let _ = std::fs::remove_file(&part);
        bail!("tải {ten} bị đứt giữa chừng, bấm lại để tải tiếp");
    }
    std::fs::rename(&part, dich)?;
    Ok(())
}

/// Giải nén zip vào `dich`; `bo_cap_dau` = bỏ thư mục gốc trong zip (zip mã nguồn GitHub).
fn giai_nen(zip: &Path, dich: &Path, bo_cap_dau: bool) -> Result<()> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip)?)?;
    std::fs::create_dir_all(dich)?;
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        let Some(rel) = e.enclosed_name() else {
            continue;
        };
        let rel: PathBuf = if bo_cap_dau {
            rel.components().skip(1).collect()
        } else {
            rel
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let ra = dich.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&ra)?;
        } else {
            if let Some(p) = ra.parent() {
                std::fs::create_dir_all(p)?;
            }
            let mut f = std::fs::File::create(&ra)?;
            std::io::copy(&mut e, &mut f)?;
        }
    }
    Ok(())
}

/// Chạy một lệnh, đọc từng dòng (tách cả theo \r của thanh tiến độ), giết khi bấm Dừng.
/// → (thành công, vài dòng cuối để báo lỗi)
fn chay(c: &mut Command, dung: &AtomicBool, moi_dong: &dyn Fn(&str)) -> Result<(bool, String)> {
    an(c).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut con = c.spawn()?;
    let mut out = con
        .stdout
        .take()
        .ok_or_else(|| anyhow!("không đọc được tiến trình"))?;
    let mut err = con
        .stderr
        .take()
        .ok_or_else(|| anyhow!("không đọc được tiến trình"))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx2 = tx.clone();
    let doc = move |r: &mut dyn Read, tx: std::sync::mpsc::Sender<String>| {
        let mut buf = [0u8; 4096];
        let mut dong = Vec::new();
        while let Ok(n) = r.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &b in &buf[..n] {
                if b == b'\n' || b == b'\r' {
                    if !dong.is_empty() {
                        let _ = tx.send(String::from_utf8_lossy(&dong).into_owned());
                        dong.clear();
                    }
                } else {
                    dong.push(b);
                }
            }
        }
        if !dong.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&dong).into_owned());
        }
    };
    let h1 = std::thread::spawn(move || doc(&mut out, tx));
    let h2 = std::thread::spawn(move || doc(&mut err, tx2));
    let mut cuoi: Vec<String> = Vec::new();
    loop {
        if dung.load(Ordering::Relaxed) {
            let _ = con.kill();
            let _ = con.wait();
            bail!("đã dừng");
        }
        match rx.recv_timeout(std::time::Duration::from_millis(250)) {
            Ok(d) => {
                moi_dong(&d);
                cuoi.push(d);
                if cuoi.len() > 8 {
                    cuoi.remove(0);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = h1.join();
    let _ = h2.join();
    let st = con.wait()?;
    Ok((st.success(), cuoi.join("\n")))
}

fn pip(args: &[&str], ten: &str, dung: &AtomicBool, bao: &dyn Fn(&str)) -> Result<()> {
    let mut c = Command::new(python());
    c.args([
        "-m",
        "pip",
        "install",
        "--no-warn-script-location",
        "--disable-pip-version-check",
    ])
    .args(args)
    .env("PYTHONIOENCODING", "utf-8")
    .env_remove("PYTHONPATH")
    .env_remove("PYTHONHOME");
    let (ok, cuoi) = chay(&mut c, dung, &|d| {
        if d.starts_with("Downloading")
            || d.starts_with("Collecting")
            || d.starts_with("Installing")
        {
            bao(&format!(
                "Cài {ten}: {}",
                d.chars().take(90).collect::<String>()
            ));
        }
    })?;
    if !ok {
        bail!("cài {ten} lỗi:\n{cuoi}");
    }
    Ok(())
}

/// Cài công cụ (chỉ lần đầu). Làm lại được từng bước nếu bị đứt.
pub fn cai(dung: &AtomicBool, bao: &dyn Fn(&str)) -> Result<()> {
    if da_cai() {
        return Ok(());
    }
    let goc = thu_muc();
    let tam = goc.join("tai");
    std::fs::create_dir_all(&tam)?;
    // 1. Python riêng
    let py_dir = goc.join("python");
    if !python().is_file() {
        bao("Đang tải Python riêng cho công cụ xóa phụ đề...");
        let z = tam.join("python.zip");
        tai(PY_ZIP, &z, "Python", dung, bao)?;
        giai_nen(&z, &py_dir, false)?;
    }
    // đường dẫn tìm module: thư viện + mã nguồn VSR (đường dẫn tương đối tính từ thư mục python)
    std::fs::write(
        py_dir.join("python312._pth"),
        "python312.zip\r\n.\r\nLib\\site-packages\r\n..\\ma_nguon\r\nimport site\r\n",
    )?;
    if !py_dir.join("Scripts").join("pip.exe").is_file() {
        bao("Đang cài pip...");
        let gp = tam.join("get-pip.py");
        tai(GET_PIP, &gp, "pip", dung, bao)?;
        let mut c = Command::new(python());
        c.arg(&gp).arg("--no-warn-script-location");
        let (ok, cuoi) = chay(&mut c, dung, &|_| {})?;
        if !ok {
            bail!("cài pip lỗi:\n{cuoi}");
        }
    }
    // 2. Mã nguồn + mô hình (~700 MB)
    if !ma_nguon().join("backend").join("main.py").is_file() {
        let z = tam.join(format!("vsr_{}.zip", &VSR_COMMIT[..8]));
        tai(
            &format!(
                "https://codeload.github.com/YaoFANGUK/video-subtitle-remover/zip/{VSR_COMMIT}"
            ),
            &z,
            "mã nguồn + mô hình AI xóa chữ",
            dung,
            bao,
        )?;
        bao("Đang giải nén mô hình AI xóa chữ...");
        let _ = std::fs::remove_dir_all(ma_nguon());
        giai_nen(&z, &ma_nguon(), true)?;
    }
    // 3. Thư viện Python (giống Dockerfile của VSR, bản CUDA 12.6 cho card RTX)
    pip(&["paddlepaddle==3.0.0"], "PaddlePaddle (dò chữ)", dung, bao)?;
    pip(
        &[
            "torch==2.7.0",
            "torchvision==0.22.0",
            "--index-url",
            "https://download.pytorch.org/whl/cu126",
        ],
        "PyTorch CUDA (~2,5 GB)",
        dung,
        bao,
    )?;
    let req = ma_nguon().join("requirements.txt");
    pip(
        &["-r", &req.to_string_lossy()],
        "thư viện của công cụ",
        dung,
        bao,
    )?;
    std::fs::write(dau_xong(), b"ok")?;
    let _ = std::fs::remove_dir_all(&tam);
    Ok(())
}

/// (rộng, cao) của hình phim.
/// Đuôi file video mà video-subtitle-remover chấp nhận (`backend/tools/common_tools.py`).
const DUOI_VSR: [&str; 27] = [
    "mp4", "m4v", "f4v", "mov", "3gp", "3gp2", "3g2", "3gpp", "3gpp2", "ogv", "ogg", "wmv", "asf",
    "webm", "flv", "avi", "gifv", "mkv", "rm", "rmvb", "vob", "mpg", "mpeg", "mp2", "mpe", "m2v",
    "mxf",
];

fn duoi_nhan_duoc(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| DUOI_VSR.iter().any(|d| d.eq_ignore_ascii_case(e)))
}

pub fn kich_thuoc(phim: &Path) -> Result<(u32, u32)> {
    let ff = crate::video_studio::tim_ffmpeg().with_file_name("ffprobe.exe");
    let mut c = Command::new(ff);
    an(&mut c)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0:s=x",
        ])
        .arg(phim)
        .stderr(Stdio::null());
    let o = c.output()?;
    doc_kich_thuoc(&String::from_utf8_lossy(&o.stdout))
        .ok_or_else(|| anyhow!("không đọc được kích thước hình phim"))
}

fn doc_kich_thuoc(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.lines().next()?.trim().split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// Vùng tìm chữ cho VSR: (ymin, ymax, xmin, xmax) theo điểm ảnh, từ `tu`% chiều cao xuống đáy.
pub fn vung(w: u32, h: u32, tu: f32) -> (u32, u32, u32, u32) {
    let y = ((tu / 100.0).clamp(0.3, 0.95) * h as f32) as u32;
    (y, h, 0, w)
}

/// Phần trăm trong dòng tiến độ tqdm ("  42%|████  | 1234/2900 [..]").
fn phan_tram(d: &str) -> Option<f32> {
    let i = d.find("%|")?;
    let so: String = d[..i]
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    so.parse().ok()
}

/// Thời gian còn lại và tốc độ trong dòng tiến độ của tqdm:
/// `  1%|▏ | 400/39600 [20:00<32:40:00,  0.33frame/s]` → ("32:40:00", "0.33").
fn con_lai(d: &str) -> Option<(String, String)> {
    let a = d.rfind('[')?;
    let (_, sau) = d[a + 1..].split_once('<')?;
    let (con, toc) = sau.split_once(',')?;
    let toc = toc.trim().trim_end_matches(']');
    let toc = toc
        .strip_suffix("frame/s")
        .or_else(|| toc.strip_suffix("it/s"))?;
    let con = con.trim();
    (!con.is_empty() && con != "?").then(|| (con.to_string(), toc.trim().to_string()))
}

const KIEM_TRA_GPU: &str = "try:\n import torch\n if torch.cuda.is_available():\n  print('CUDA', torch.cuda.get_device_name(0))\n else:\n  print('CPU torch', torch.__version__, 'cuda', torch.version.cuda)\nexcept Exception as e:\n print('LOI', e)\n";

/// PyTorch có dùng được card NVIDIA không: Ok(tên card) hoặc Err(lý do).
fn kiem_tra_gpu() -> Result<std::result::Result<String, String>> {
    let mut c = Command::new(python());
    let o = an(&mut c)
        .args(["-c", KIEM_TRA_GPU])
        .current_dir(thu_muc())
        .env("PYTHONIOENCODING", "utf-8")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    let ra = String::from_utf8_lossy(&o.stdout);
    let dong = ra.lines().last().unwrap_or("").trim().to_string();
    Ok(match dong.strip_prefix("CUDA ") {
        Some(ten) => Ok(ten.to_string()),
        None if dong.is_empty() => Err("Python không chạy được".into()),
        None => Err(dong),
    })
}

/// Bảo đảm AI chạy trên card đồ họa: thiếu thì cài lại PyTorch bản CUDA; vẫn không được thì báo lỗi
/// (chạy bằng CPU quá chậm: phim 22 phút mất hơn một ngày).
fn bao_dam_gpu(dung: &AtomicBool, bao: &dyn Fn(&str)) -> Result<String> {
    bao("Đang kiểm tra card đồ họa cho AI...");
    if let Ok(ten) = kiem_tra_gpu()? {
        return Ok(ten);
    }
    bao("AI chưa dùng được card đồ họa – đang cài lại PyTorch bản cho card NVIDIA (~2,5 GB)...");
    pip(
        &[
            "torch==2.7.0",
            "torchvision==0.22.0",
            "--force-reinstall",
            "--no-deps",
            "--index-url",
            "https://download.pytorch.org/whl/cu126",
        ],
        "PyTorch CUDA (~2,5 GB)",
        dung,
        bao,
    )?;
    match kiem_tra_gpu()? {
        Ok(ten) => Ok(ten),
        Err(ly_do) => bail!(
            "AI không dùng được card đồ họa NVIDIA ({ly_do}). Hãy cập nhật driver NVIDIA mới nhất \
(GeForce Experience hoặc nvidia.com) rồi bấm lại. Chạy bằng CPU thì phim 22 phút mất hơn một ngày nên app không chạy."
        ),
    }
}

/// Chế độ của video-subtitle-remover: `sttn-auto` xử lý mọi khung; `sttn-det` dò chữ trước rồi chỉ
/// xử lý khung có chữ (nhanh hơn khi chữ không hiện suốt phim, nhưng dò chữ chạy CPU và có thể sót).
fn che_do(nhanh: bool) -> &'static str {
    if nhanh {
        "sttn-det"
    } else {
        "sttn-auto"
    }
}

/// Tên file phim sạch chữ đặt cạnh phim gốc.
pub fn ten_ra(phim: &Path) -> PathBuf {
    let ten = phim
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    phim.with_file_name(format!("{ten}_khongsub.mp4"))
}

/// Xóa phụ đề in trong hình của `phim` ở vùng từ `tu`% chiều cao xuống đáy → file phim mới.
pub fn xoa(
    phim: &Path,
    tu: f32,
    nhanh: bool,
    dung: &AtomicBool,
    bao: &dyn Fn(&str),
    tien: &dyn Fn(f32),
) -> Result<PathBuf> {
    if !da_cai() {
        cai(dung, bao)?;
    }
    let (w, h) = kich_thuoc(phim)?;
    let (y0, y1, x0, x1) = vung(w, h, tu);
    let ra = ten_ra(phim);
    let _ = std::fs::remove_file(&ra);
    // công cụ chỉ nhận một số đuôi file (.ts, .m2ts… bị từ chối) → đóng gói lại sang .mkv (không nén lại)
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tam = thu_muc().join(format!("tam_vao_{ts}.mkv"));
    let _ = std::fs::remove_file(&tam);
    let vao = if duoi_nhan_duoc(phim) {
        phim.to_path_buf()
    } else {
        bao("Đang đóng gói lại phim để công cụ AI đọc được...");
        let mut c = Command::new(crate::video_studio::tim_ffmpeg());
        let ok = an(&mut c)
            .args(["-nostdin", "-y", "-v", "error", "-i"])
            .arg(phim)
            .args(["-map", "0:v:0", "-map", "0:a?", "-c", "copy"])
            .arg(&tam)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?
            .success();
        if !ok || !tam.is_file() {
            bail!("không đóng gói lại được phim (FFmpeg lỗi)");
        }
        tam.clone()
    };
    let card = bao_dam_gpu(dung, bao)?;
    bao(&format!("AI đang xóa chữ tiếng Anh trên card {card}..."));
    let mut c = Command::new(python());
    c.arg("-u")
        .arg(ma_nguon().join("backend").join("main.py"))
        .arg("-i")
        .arg(&vao)
        .arg("-o")
        .arg(&ra)
        .arg("-c")
        .args([y0, y1, x0, x1].map(|v| v.to_string()))
        .args(["--inpaint-mode", che_do(nhanh)])
        .current_dir(ma_nguon())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME");
    let nk = std::sync::Mutex::new(
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(thu_muc().join("nhat_ky.txt"))
            .ok(),
    );
    let (ok, cuoi) = chay(&mut c, dung, &|d| {
        if let Some(f) = nk.lock().unwrap().as_mut() {
            let _ = writeln!(f, "{d}");
        }
        if let Some(p) = phan_tram(d) {
            tien(p / 100.0);
            if let Some((con, toc)) = con_lai(d) {
                bao(&format!(
                    "AI đang xóa chữ tiếng Anh trên card {card}: {p:.0}% – còn khoảng {con} ({toc} khung hình/giây)"
                ));
            }
        }
    })?;
    let _ = std::fs::remove_file(&tam);
    if !ok || !ra.is_file() {
        bail!(
            "công cụ xóa phụ đề bị lỗi – xem {}\n{cuoi}",
            thu_muc().join("nhat_ky.txt").display()
        );
    }
    Ok(ra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_tien_do_va_vung() {
        assert_eq!(
            phan_tram(" 42%|████      | 1234/2900 [01:02<02:00, 20.1frame/s]"),
            Some(42.0)
        );
        assert_eq!(phan_tram("100%|██████████| 10/10"), Some(100.0));
        assert_eq!(phan_tram("Loading model"), None);
        assert_eq!(vung(1920, 1080, 70.0), (756, 1080, 0, 1920));
        assert_eq!(doc_kich_thuoc("1920x1080\n"), Some((1920, 1080)));
        assert_eq!(doc_kich_thuoc(""), None);
        assert_eq!(che_do(true), "sttn-det");
        assert_eq!(che_do(false), "sttn-auto");
        assert!(duoi_nhan_duoc(Path::new("D:/a.MP4")));
        assert_eq!(
            con_lai("  1%|▏         | 400/39600 [20:00<32:40:00,  0.33frame/s]"),
            Some(("32:40:00".into(), "0.33".into()))
        );
        assert_eq!(
            con_lai(" 50%|█████     | 5/10 [00:01<00:01, 45.10it/s]"),
            Some(("00:01".into(), "45.10".into()))
        );
        assert_eq!(con_lai("  0%|          | 0/10 [00:00<?, ?frame/s]"), None);
        assert_eq!(con_lai("Loading model"), None);
        assert!(!duoi_nhan_duoc(Path::new("D:/a.ts")));
        assert!(!duoi_nhan_duoc(Path::new("D:/phim không đuôi")));
        assert_eq!(
            ten_ra(Path::new("D:/phim/a b.mkv")),
            PathBuf::from("D:/phim/a b_khongsub.mp4")
        );
    }
}
