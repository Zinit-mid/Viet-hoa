//! Xuất và ghép video bằng FFmpeg, không chạy shell.
use eframe::egui;
use std::{path::PathBuf, process::{Command, Stdio}, os::windows::process::CommandExt, sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}}};

#[derive(Default)]
pub struct Studio {
    files: Vec<PathBuf>,
    status: Arc<Mutex<String>>,
    busy: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    soft: bool,
}
impl Studio {
    pub fn ve(&mut self, ui: &mut egui::Ui, video: Option<&std::path::Path>, sub: Option<&std::path::Path>) {
        ui.separator();
        ui.heading("Xuất và ghép video");
        let busy = self.busy.load(Ordering::SeqCst);
        ui.add_enabled_ui(!busy, |ui| {
            ui.checkbox(&mut self.soft, "Đính kèm phụ đề SRT (MKV)");
            if ui.add_enabled(video.is_some(),egui::Button::new("Xuất video hiện tại")).clicked() {
                if let Some(p) = video {
                    self.start(vec![p.to_owned()], if self.soft {sub.map(|s|s.to_owned())} else {None}, false);
                }
            }
            if ui.button("Thêm video để ghép").clicked() {
                if let Some(paths)=rfd::FileDialog::new().add_filter("Video",&["mp4","mkv","mov","avi","webm","ts","m2ts"]).pick_files(){ self.files.extend(paths); }
            }
            let mut action=None;
            for (i,p) in self.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(p.display().to_string());
                    if i>0 && ui.small_button("↑").clicked(){action=Some((i,0));}
                    if i+1<self.files.len() && ui.small_button("↓").clicked(){action=Some((i,1));}
                    if ui.small_button("Xóa").clicked(){action=Some((i,2));}
                });
            }
            if let Some((i,a))=action {match a {0=>self.files.swap(i,i-1),1=>self.files.swap(i,i+1),_=>{self.files.remove(i);}}}
            if ui.add_enabled(self.files.len()>1,egui::Button::new("Ghép nhanh (cùng codec/thông số)")).clicked(){self.start(self.files.clone(),None,true);}
        });
        if busy {
            if ui.button("Hủy xử lý").clicked(){self.cancel.store(true,Ordering::SeqCst);}
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        ui.label(self.status.lock().unwrap().as_str());
    }
    fn start(&self, files: Vec<PathBuf>, sub: Option<PathBuf>, merge: bool) {
        let Some(out)=rfd::FileDialog::new().set_file_name("video.mkv").add_filter("Matroska",&["mkv"]).save_file() else {return;};
        if out.exists() || out.extension().and_then(|s|s.to_str()).map(|s|!s.eq_ignore_ascii_case("mkv")).unwrap_or(true) {
            *self.status.lock().unwrap()="Chọn tên MKV mới, không ghi đè file.".into();return;
        }
        let (busy,cancel,status)=(self.busy.clone(),self.cancel.clone(),self.status.clone());
        cancel.store(false,Ordering::SeqCst);busy.store(true,Ordering::SeqCst);
        *status.lock().unwrap()="Đang xử lý video…".into();
        std::thread::spawn(move || {
            let result=(|| -> anyhow::Result<()> {
                let exe=crate::duong_dan::cong_cu().join("ffmpeg").join("ffmpeg.exe");
                anyhow::ensure!(exe.is_file(),"Thiếu FFmpeg: {}",exe.display());
                let mut cmd=Command::new(exe);
                cmd.creation_flags(0x08000000).args(["-nostdin","-n","-v","error"]);
                // Ghép nhanh bằng concat demuxer; đường dẫn được kiểm tra và escape theo cú pháp FFmpeg.
                let list=if merge {
                    let mut list=String::from("ffconcat version 1.0\n");
                    for p in &files {let p=p.canonicalize()?; let s=p.to_str().ok_or_else(||anyhow::anyhow!("Đường dẫn không hợp lệ"))?;
                        anyhow::ensure!(!s.contains(['\r','\n']),"Tên file không hợp lệ");
                        let s=s.strip_prefix(r"\\?\").unwrap_or(s).replace('\\',"/");
                        list.push_str(&format!("file '{}'\n",s.replace('\'',"'\\''")));
                    }
                    let mut p=out.clone();p.set_extension("ffconcat");
                    let mut f=std::fs::OpenOptions::new().write(true).create_new(true).open(&p)?;
                    use std::io::Write; if let Err(e)=f.write_all(list.as_bytes()){drop(f);let _=std::fs::remove_file(&p);return Err(e.into());}
                    cmd.args(["-f","concat","-safe","0","-i"]).arg(&p);Some(p)
                } else {cmd.arg("-i").arg(&files[0]);None};
                if let Some(s)=sub {cmd.arg("-i").arg(s).args(["-map","0:v:0","-map","0:a?","-map","1:s:0","-metadata:s:s:0","language=vie"]); }
                else {cmd.args(["-map","0:v:0","-map","0:a?"]);}
                cmd.args(["-c","copy"]).arg(&out).stdout(Stdio::null()).stderr(Stdio::null());
                let result=(|| -> anyhow::Result<()> {
                    let mut child=cmd.spawn()?;
                    loop {
                        if let Some(s)=child.try_wait()? {anyhow::ensure!(s.success(),"FFmpeg lỗi; kiểm tra codec và thông số nguồn.");break;}
                        if cancel.load(Ordering::SeqCst){let _=child.kill();let _=child.wait();anyhow::bail!("Đã hủy; kiểm tra file đầu ra chưa hoàn chỉnh.");}
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    Ok(())
                })();
                if let Some(p)=list {let _=std::fs::remove_file(p);}
                result
            })();
            *status.lock().unwrap()=match result {Ok(())=>format!("Đã xuất: {}",out.display()),Err(e)=>format!("Lỗi: {e}")};
            busy.store(false,Ordering::SeqCst);
        });
    }
}
