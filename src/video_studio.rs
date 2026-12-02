//! Xuất và ghép video bằng FFmpeg, không chạy shell.
use eframe::egui;
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

/// ffmpeg.exe của app: `cong_cu\ffmpeg\bin\ffmpeg.exe` (chuẩn), hoặc `cong_cu\ffmpeg\ffmpeg.exe`.
fn tim_ffmpeg() -> PathBuf {
    let g = crate::duong_dan::cong_cu().join("ffmpeg");
    let chuan = g.join("bin").join("ffmpeg.exe");
    if chuan.is_file() {
        return chuan;
    }
    let phu = g.join("ffmpeg.exe");
    if phu.is_file() {
        phu
    } else {
        chuan
    }
}

#[derive(Default)]
pub struct Studio {
    files: Vec<PathBuf>,
    status: Arc<Mutex<String>>,
    busy: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    soft: bool,
    encoder: usize,
    mp4: bool,
    normalized: bool,
}
impl Studio {
    pub fn ve(
        &mut self,
        ui: &mut egui::Ui,
        video: Option<&std::path::Path>,
        sub: Option<&std::path::Path>,
    ) {
        ui.separator();
        ui.heading("Xuất và ghép video");
        let busy = self.busy.load(Ordering::SeqCst);
        ui.add_enabled_ui(!busy, |ui| {
            ui.checkbox(&mut self.soft, "Đính kèm phụ đề SRT");
            ui.checkbox(&mut self.mp4, "Xuất MP4 (bỏ chọn: MKV)");
            egui::ComboBox::from_id_salt("video_encoder")
                .selected_text(
                    [
                        "Giữ nguyên codec",
                        "H.264 CPU",
                        "H.264 NVIDIA",
                        "H.265 CPU",
                        "H.265 NVIDIA",
                    ][self.encoder],
                )
                .show_ui(ui, |ui| {
                    for (i, label) in [
                        "Giữ nguyên codec",
                        "H.264 CPU",
                        "H.264 NVIDIA",
                        "H.265 CPU",
                        "H.265 NVIDIA",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.selectable_value(&mut self.encoder, i, *label);
                    }
                });
            if ui
                .add_enabled(video.is_some(), egui::Button::new("Xuất video hiện tại"))
                .clicked()
            {
                if let Some(p) = video {
                    self.start(
                        vec![p.to_owned()],
                        if self.soft {
                            sub.map(|s| s.to_owned())
                        } else {
                            None
                        },
                        false,
                    );
                }
            }
            if ui.button("Thêm video để ghép").clicked() {
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter("Video", &["mp4", "mkv", "mov", "avi", "webm", "ts", "m2ts"])
                    .pick_files()
                {
                    self.files.extend(paths);
                }
            }
            let mut action = None;
            for (i, p) in self.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(p.display().to_string());
                    if i > 0 && ui.small_button("↑").clicked() {
                        action = Some((i, 0));
                    }
                    if i + 1 < self.files.len() && ui.small_button("↓").clicked() {
                        action = Some((i, 1));
                    }
                    if ui.small_button("Xóa").clicked() {
                        action = Some((i, 2));
                    }
                });
            }
            if let Some((i, a)) = action {
                match a {
                    0 => self.files.swap(i, i - 1),
                    1 => self.files.swap(i, i + 1),
                    _ => {
                        self.files.remove(i);
                    }
                }
            }
            ui.checkbox(
                &mut self.normalized,
                "Chuẩn hóa video khác định dạng (1080p, 30 fps)",
            );
            if ui
                .add_enabled(self.files.len() > 1, egui::Button::new("Ghép video"))
                .clicked()
            {
                self.start(self.files.clone(), None, true);
            }
        });
        if busy {
            if ui.button("Hủy xử lý").clicked() {
                self.cancel.store(true, Ordering::SeqCst);
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        ui.label(self.status.lock().unwrap().as_str());
    }
    /// Đang xuất phim? + dòng trạng thái.
    pub fn trang_thai(&self) -> (bool, String) {
        (
            self.busy.load(Ordering::SeqCst),
            self.status.lock().unwrap().clone(),
        )
    }

    pub fn huy(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Xuất phim kèm phụ đề tiếng Việt in thẳng vào hình ra thư mục `thu_muc`.
    /// `che` = Some(..) → che hẳn chữ Anh dính sẵn trong phim ở dải đó và đặt chữ Việt vào dải.
    /// Phim đã thuyết minh cũng xuất qua đây để có đủ giọng Việt + phụ đề Việt.
    pub fn xuat_nhanh(
        &self,
        video: &std::path::Path,
        srt: &std::path::Path,
        che: Option<crate::phu_de_phim::Che>,
        thu_muc: PathBuf,
    ) {
        if self.busy.load(Ordering::SeqCst) {
            return;
        }
        let (video, srt) = (video.to_owned(), srt.to_owned());
        let (busy, cancel, status) = (self.busy.clone(), self.cancel.clone(), self.status.clone());
        cancel.store(false, Ordering::SeqCst);
        busy.store(true, Ordering::SeqCst);
        *status.lock().unwrap() = "Đang chuẩn bị xuất phim…".into();
        std::thread::spawn(move || {
            let kq = (|| -> anyhow::Result<PathBuf> {
                let exe = tim_ffmpeg();
                anyhow::ensure!(exe.is_file(), "Thiếu FFmpeg: {}", exe.display());
                anyhow::ensure!(video.is_file(), "Không thấy file phim");
                let tam = crate::duong_dan::du_lieu().join("tam").join("xuat_phim");
                let _ = std::fs::remove_dir_all(&tam);
                std::fs::create_dir_all(&tam)?;
                let srt_txt = std::fs::read_to_string(&srt)?;
                std::fs::write(
                    tam.join("sub.ass"),
                    crate::phu_de_phim::srt_sang_ass(&srt_txt, che.map(|c| c.ti_le().1 * 100.0)),
                )?;
                std::fs::create_dir_all(&thu_muc)?;
                let ten: String = video
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "phim".into())
                    .chars()
                    .map(|c| {
                        if c.is_alphanumeric() || " _-()[]".contains(c) {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let mut out = thu_muc.join(format!("{ten}_vietsub.mp4"));
                let mut n = 2;
                while out.exists() {
                    out = thu_muc.join(format!("{ten}_vietsub_{n}.mp4"));
                    n += 1;
                }
                let vf = match che {
                    Some(c) => format!("{},subtitles=sub.ass", crate::phu_de_phim::loc_che(&c)),
                    None => "subtitles=sub.ass".to_string(),
                };
                let mut cmd = Command::new(exe);
                cmd.creation_flags(0x08000000)
                    .current_dir(&tam)
                    .args([
                        "-nostdin",
                        "-y",
                        "-v",
                        "error",
                        "-progress",
                        "pipe:1",
                        "-nostats",
                        "-i",
                    ])
                    .arg(&video)
                    .args(["-map", "0:v:0", "-map", "0:a?", "-vf", &vf])
                    .args([
                        "-c:v",
                        "libx264",
                        "-preset",
                        "veryfast",
                        "-crf",
                        "20",
                        "-pix_fmt",
                        "yuv420p",
                        "-c:a",
                        "aac",
                        "-b:a",
                        "192k",
                        "-movflags",
                        "+faststart",
                    ])
                    .arg(&out)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                let mut child = cmd.spawn()?;
                let (o, e) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
                let st = status.clone();
                let doc_o = std::thread::spawn(move || {
                    use std::io::BufRead;
                    for l in std::io::BufReader::new(o).lines().map_while(Result::ok) {
                        if let Some(v) = l.strip_prefix("out_time_us=") {
                            if let Ok(us) = v.trim().parse::<u64>() {
                                let s = us / 1_000_000;
                                *st.lock().unwrap() = format!(
                                    "Đang xuất phim… đã xong {:02}:{:02}:{:02} phim (có thể mất vài phút)",
                                    s / 3600,
                                    s / 60 % 60,
                                    s % 60
                                );
                            }
                        }
                    }
                });
                let doc_e = std::thread::spawn(move || {
                    use std::io::Read;
                    let mut s = String::new();
                    let _ = std::io::BufReader::new(e).read_to_string(&mut s);
                    s
                });
                let ket = loop {
                    if let Some(s) = child.try_wait()? {
                        break s;
                    }
                    if cancel.load(Ordering::SeqCst) {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = std::fs::remove_file(&out);
                        anyhow::bail!("Đã hủy xuất phim.");
                    }
                    std::thread::sleep(std::time::Duration::from_millis(150));
                };
                let _ = doc_o.join();
                let log = doc_e.join().unwrap_or_default();
                let _ = std::fs::remove_dir_all(&tam);
                if !ket.success() {
                    let _ = std::fs::remove_file(&out);
                    anyhow::bail!("FFmpeg lỗi: {}", log.trim());
                }
                Ok(out)
            })();
            *status.lock().unwrap() = match kq {
                Ok(p) => format!("Đã xuất phim: {}", p.display()),
                Err(e) => format!("Lỗi: {e}"),
            };
            busy.store(false, Ordering::SeqCst);
        });
    }

    fn start(&self, files: Vec<PathBuf>, sub: Option<PathBuf>, merge: bool) {
        let ext = if self.mp4 { "mp4" } else { "mkv" };
        let name = format!("video.{ext}");
        let Some(out) = rfd::FileDialog::new()
            .set_file_name(&name)
            .add_filter("Video", &[ext])
            .save_file()
        else {
            return;
        };
        if out.exists()
            || out
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| !s.eq_ignore_ascii_case(ext))
                .unwrap_or(true)
        {
            *self.status.lock().unwrap() = "Chọn tên video mới, không ghi đè file.".into();
            return;
        }
        let normalized = merge && self.normalized;
        let encoder = if normalized && self.encoder == 0 {
            1
        } else {
            self.encoder
        };
        let mp4 = self.mp4;
        let (busy, cancel, status) = (self.busy.clone(), self.cancel.clone(), self.status.clone());
        cancel.store(false, Ordering::SeqCst);
        busy.store(true, Ordering::SeqCst);
        *status.lock().unwrap() = "Đang xử lý video…".into();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let exe = tim_ffmpeg();
                anyhow::ensure!(exe.is_file(), "Thiếu FFmpeg: {}", exe.display());
                let mut cmd = Command::new(exe);
                cmd.creation_flags(0x08000000)
                    .args(["-nostdin", "-n", "-v", "error"]);
                // Ghép nhanh bằng concat demuxer; đường dẫn được kiểm tra và escape theo cú pháp FFmpeg.
                let list = if normalized {
                    // Each input must have video and audio; absent audio is reported by FFmpeg.
                    for p in &files {
                        cmd.arg("-i").arg(p);
                    }
                    let mut graph = String::new();
                    for i in 0..files.len() {
                        graph.push_str(&format!("[{i}:v:0]scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30,format=yuv420p,setpts=PTS-STARTPTS[v{i}];[{i}:a:0]aresample=48000,aformat=channel_layouts=stereo,asetpts=PTS-STARTPTS[a{i}];"));
                    }
                    for i in 0..files.len() {
                        graph.push_str(&format!("[v{i}][a{i}]"));
                    }
                    graph.push_str(&format!("concat=n={}:v=1:a=1[vout][aout]", files.len()));
                    cmd.arg("-filter_complex").arg(graph);
                    None
                } else if merge {
                    let mut list = String::from("ffconcat version 1.0\n");
                    for p in &files {
                        let p = p.canonicalize()?;
                        let s = p
                            .to_str()
                            .ok_or_else(|| anyhow::anyhow!("Đường dẫn không hợp lệ"))?;
                        anyhow::ensure!(!s.contains(['\r', '\n']), "Tên file không hợp lệ");
                        let s = s.strip_prefix(r"\\?\").unwrap_or(s).replace('\\', "/");
                        list.push_str(&format!("file '{}'\n", s.replace('\'', "'\\''")));
                    }
                    let mut p = out.clone();
                    p.set_extension("ffconcat");
                    let mut f = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&p)?;
                    use std::io::Write;
                    if let Err(e) = f.write_all(list.as_bytes()) {
                        drop(f);
                        let _ = std::fs::remove_file(&p);
                        return Err(e.into());
                    }
                    cmd.args(["-f", "concat", "-safe", "0", "-i"]).arg(&p);
                    Some(p)
                } else {
                    cmd.arg("-i").arg(&files[0]);
                    None
                };
                if normalized {
                    cmd.args(["-map", "[vout]", "-map", "[aout]"]);
                } else if let Some(s) = sub {
                    cmd.arg("-i").arg(s).args([
                        "-map",
                        "0:v:0",
                        "-map",
                        "0:a?",
                        "-map",
                        "1:s:0",
                        "-metadata:s:s:0",
                        "language=vie",
                    ]);
                } else {
                    cmd.args(["-map", "0:v:0", "-map", "0:a?"]);
                }
                if encoder == 0 {
                    cmd.args(["-c", "copy"]);
                } else {
                    let codec = ["copy", "libx264", "h264_nvenc", "libx265", "hevc_nvenc"][encoder];
                    cmd.args([
                        "-c:v", codec, "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k",
                    ]);
                }
                if mp4 {
                    cmd.args(["-c:s", "mov_text", "-movflags", "+faststart"]);
                }
                cmd.arg(&out).stdout(Stdio::null()).stderr(Stdio::piped());
                let result = (|| -> anyhow::Result<()> {
                    let mut child = cmd.spawn()?;
                    let stderr = child.stderr.take().unwrap();
                    let reader = std::thread::spawn(move || {
                        use std::io::Read;
                        let mut s = String::new();
                        let _ = std::io::BufReader::new(stderr).read_to_string(&mut s);
                        s
                    });
                    loop {
                        if let Some(s) = child.try_wait()? {
                            let log = reader.join().unwrap_or_default();
                            anyhow::ensure!(s.success(), "FFmpeg lỗi: {log}");
                            break;
                        }
                        if cancel.load(Ordering::SeqCst) {
                            let _ = child.kill();
                            let _ = child.wait();
                            let _ = reader.join();
                            anyhow::bail!("Đã hủy; kiểm tra file đầu ra chưa hoàn chỉnh.");
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    Ok(())
                })();
                if let Some(p) = list {
                    let _ = std::fs::remove_file(p);
                }
                result
            })();
            *status.lock().unwrap() = match result {
                Ok(()) => format!("Đã xuất: {}", out.display()),
                Err(e) => format!("Lỗi: {e}"),
            };
            busy.store(false, Ordering::SeqCst);
        });
    }
}
