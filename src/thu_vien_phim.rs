//! Trang "Trình phát video" kiểu Media Player của Windows 11: Trang chủ (phương tiện gần đây có ảnh
//! thu nhỏ), Thư viện video, Thư viện nhạc, Hàng chờ phát, Danh sách phát, ô tìm kiếm, nút Mở file
//! và thanh phát nhỏ ở đáy cửa sổ app.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, Color32, RichText, Vec2};
use serde::{Deserialize, Serialize};

use crate::kieu::{self, bieu_tuong};
use crate::video_preview::{Nut, Preview};

const DUOI_VIDEO: [&str; 12] = [
    "mp4", "mkv", "avi", "mov", "webm", "m4v", "ts", "flv", "wmv", "m2ts", "mpg", "mpeg",
];
const DUOI_NHAC: [&str; 8] = ["mp3", "m4a", "wav", "flac", "aac", "ogg", "opus", "wma"];
const TOI_DA_GAN_DAY: usize = 60;
const ANH_W: u32 = 320;
const ANH_H: u32 = 180;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct DanhSach {
    ten: String,
    muc: Vec<PathBuf>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct DuLieu {
    gan_day: Vec<PathBuf>,
    /// thư mục người dùng thêm vào thư viện (ngoài Video / Nhạc của Windows)
    thu_muc: Vec<PathBuf>,
    ds_phat: Vec<DanhSach>,
    /// file người dùng bấm ✕ để không hiện trong Thư viện video / nhạc nữa (file trên ổ đĩa giữ nguyên)
    an: Vec<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Muc {
    TrangChu,
    Video,
    Nhac,
    HangCho,
    DanhSach,
}

enum AnhNho {
    Dang,
    Co(egui::TextureHandle),
    Khong,
}

/// Việc người dùng bấm trên một ô / dòng phim.
enum Lenh {
    Phat(Vec<PathBuf>, usize),
    ThemHangCho(Vec<PathBuf>),
    ThemVaoDs(usize, PathBuf),
    BoKhoiGanDay(PathBuf),
    BoKhoiDs(usize, usize),
    /// ẩn khỏi Thư viện video / nhạc (và bỏ khỏi gần đây)
    AnKhoiThuVien(PathBuf),
}

pub struct ThuVien {
    dl: DuLieu,
    muc: Muc,
    tim: String,
    video: Vec<PathBuf>,
    nhac: Vec<PathBuf>,
    quet: Option<Receiver<(Vec<PathBuf>, Vec<PathBuf>)>>,
    anh: HashMap<PathBuf, AnhNho>,
    gui_anh: Sender<PathBuf>,
    nhan_anh: Receiver<(PathBuf, Option<Vec<u8>>)>,
    ds_chon: usize,
    ten_ds_moi: String,
    /// phim vừa ghi vào "gần đây" (để không ghi lặp mỗi khung hình)
    da_ghi: Option<PathBuf>,
    /// đang kéo thanh tua trên thanh phát nhỏ (giây)
    keo: Option<f64>,
}

impl Default for ThuVien {
    fn default() -> Self {
        let (gui_anh, nhan_viec) = channel::<PathBuf>();
        let (tra, nhan_anh) = channel();
        std::thread::spawn(move || {
            while let Ok(p) = nhan_viec.recv() {
                let anh = tao_anh_nho(&p);
                if tra.send((p, anh)).is_err() {
                    break;
                }
            }
        });
        let dl = std::fs::read(tep())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut tv = Self {
            dl,
            muc: Muc::TrangChu,
            tim: String::new(),
            video: Vec::new(),
            nhac: Vec::new(),
            quet: None,
            anh: HashMap::new(),
            gui_anh,
            nhan_anh,
            ds_chon: 0,
            ten_ds_moi: String::new(),
            da_ghi: None,
            keo: None,
        };
        tv.quet_lai();
        tv
    }
}

fn tep() -> PathBuf {
    crate::duong_dan::file_du_lieu("thu_vien_phim.json")
}

fn la(p: &Path, duoi: &[&str]) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| duoi.iter().any(|d| d.eq_ignore_ascii_case(e)))
}

fn ten(p: &Path) -> String {
    p.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Thư mục Video và Nhạc mặc định của Windows.
fn thu_muc_windows() -> Vec<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|h| vec![h.join("Videos"), h.join("Music")])
        .unwrap_or_default()
}

/// Tìm phim / nhạc trong các thư mục (sâu tối đa 4 cấp, tối đa 5000 file).
fn quet(goc: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut v, mut n) = (Vec::new(), Vec::new());
    let mut hang: Vec<(PathBuf, u8)> = goc.iter().map(|p| (p.clone(), 0)).collect();
    while let Some((d, sau)) = hang.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if sau < 4 {
                    hang.push((p, sau + 1));
                }
            } else if la(&p, &DUOI_VIDEO) {
                v.push(p);
            } else if la(&p, &DUOI_NHAC) {
                n.push(p);
            }
            if v.len() + n.len() >= 5000 {
                break;
            }
        }
    }
    v.sort();
    v.dedup();
    n.sort();
    n.dedup();
    (v, n)
}

/// Ảnh thu nhỏ RGBA 320x180 lấy ở giây 20 (phim ngắn: khung đầu) bằng FFmpeg.
fn tao_anh_nho(p: &Path) -> Option<Vec<u8>> {
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;
    let exe = crate::video_studio::tim_ffmpeg();
    if !exe.is_file() {
        return None;
    }
    let vf = format!(
        "scale={ANH_W}:{ANH_H}:force_original_aspect_ratio=decrease,pad={ANH_W}:{ANH_H}:(ow-iw)/2:(oh-ih)/2"
    );
    for ss in ["20", "0"] {
        let mut c = std::process::Command::new(&exe);
        #[cfg(windows)]
        c.creation_flags(0x08000000);
        let ra = c
            .args(["-nostdin", "-v", "error", "-ss", ss, "-i"])
            .arg(p)
            .args(["-map", "0:v:0", "-frames:v", "1", "-vf", &vf])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if ra.stdout.len() == (ANH_W * ANH_H * 4) as usize {
            return Some(ra.stdout);
        }
    }
    None
}

fn gio(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Lọc theo ô tìm kiếm (không phân biệt hoa thường).
fn khop(p: &Path, tim: &str) -> bool {
    tim.is_empty() || ten(p).to_lowercase().contains(&tim.to_lowercase())
}

/// Chữ có biểu tượng Windows phía trước (cho mục điều hướng / nút).
fn nhan_bt(ma: char, chu: &str) -> egui::text::LayoutJob {
    let mut j = egui::text::LayoutJob::default();
    let dang = |f: egui::FontId| egui::TextFormat {
        font_id: f,
        color: kieu::CHU,
        valign: egui::Align::Center,
        ..Default::default()
    };
    j.append(
        &ma.to_string(),
        0.0,
        dang(egui::FontId::new(16.0, kieu::bieu_tuong_ho())),
    );
    j.append(chu, 10.0, dang(egui::FontId::proportional(15.0)));
    j
}

/// Nút biểu tượng tròn kiểu Media Player.
fn nut_bt(ui: &mut egui::Ui, ma: char, co: f32, goi_y: &str) -> bool {
    ui.add(egui::Button::new(bieu_tuong(ma, co)).frame(false))
        .on_hover_text(goi_y)
        .clicked()
}

impl ThuVien {
    fn luu(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(&self.dl) {
            let _ = std::fs::write(tep(), b);
        }
    }

    fn quet_lai(&mut self) {
        let mut goc = thu_muc_windows();
        goc.extend(self.dl.thu_muc.iter().cloned());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(quet(&goc));
        });
        self.quet = Some(rx);
    }

    /// Ghi phim đang phát vào "Phương tiện gần đây".
    pub fn ghi_gan_day(&mut self, p: &Path) {
        if self.da_ghi.as_deref() == Some(p) {
            return;
        }
        self.da_ghi = Some(p.to_owned());
        self.dl.gan_day.retain(|x| x != p);
        self.dl.gan_day.insert(0, p.to_owned());
        self.dl.gan_day.truncate(TOI_DA_GAN_DAY);
        self.luu();
    }

    fn nhan_ket_qua(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.quet {
            if let Ok((v, n)) = rx.try_recv() {
                (self.video, self.nhac) = (v, n);
                self.quet = None;
            }
        }
        while let Ok((p, anh)) = self.nhan_anh.try_recv() {
            let a = match anh {
                Some(b) => AnhNho::Co(ctx.load_texture(
                    format!("anh_nho:{}", p.display()),
                    egui::ColorImage::from_rgba_unmultiplied([ANH_W as usize, ANH_H as usize], &b),
                    egui::TextureOptions::LINEAR,
                )),
                None => AnhNho::Khong,
            };
            self.anh.insert(p, a);
        }
    }

    fn anh_cua(&mut self, p: &Path) -> Option<egui::TextureHandle> {
        if !la(p, &DUOI_VIDEO) {
            return None;
        }
        match self.anh.get(p) {
            Some(AnhNho::Co(t)) => Some(t.clone()),
            Some(_) => None,
            None => {
                self.anh.insert(p.to_owned(), AnhNho::Dang);
                let _ = self.gui_anh.send(p.to_owned());
                None
            }
        }
    }

    /// Cả trang thư viện.
    pub fn ve(&mut self, ui: &mut egui::Ui, pv: &mut Preview) {
        self.nhan_ket_qua(ui.ctx());
        if self.quet.is_some() || self.anh.values().any(|a| matches!(a, AnhNho::Dang)) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        let rong = ui.available_width() >= 760.0;
        if rong {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(190.0, ui.available_height().min(600.0)),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(190.0);
                        self.ve_dieu_huong(ui, pv, true);
                    },
                );
                ui.separator();
                ui.vertical(|ui| self.ve_noi_dung(ui, pv));
            });
        } else {
            self.ve_dieu_huong(ui, pv, false);
            ui.separator();
            self.ve_noi_dung(ui, pv);
        }
    }

    fn ve_dieu_huong(&mut self, ui: &mut egui::Ui, pv: &mut Preview, doc: bool) {
        let muc = [
            (Muc::TrangChu, '\u{E80F}', "Trang chủ"),
            (Muc::Video, '\u{E714}', "Thư viện video"),
            (Muc::Nhac, '\u{E8D6}', "Thư viện nhạc"),
            (Muc::HangCho, '\u{E8FD}', "Hàng chờ phát"),
            (Muc::DanhSach, '\u{E90B}', "Danh sách phát"),
        ];
        let ve_nut = |ui: &mut egui::Ui, this: &mut Self| {
            for (m, ma, chu) in muc {
                if ui
                    .selectable_label(this.muc == m, nhan_bt(ma, chu))
                    .clicked()
                {
                    this.muc = m;
                }
            }
        };
        let o_tim = |ui: &mut egui::Ui, tim: &mut String| {
            ui.add(
                egui::TextEdit::singleline(tim)
                    .hint_text("Tìm kiếm")
                    .desired_width(180.0),
            );
        };
        if doc {
            o_tim(ui, &mut self.tim);
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ve_nut(ui, self);
            ui.add_space(10.0);
            self.nut_mo_file(ui, pv);
        } else {
            ui.horizontal_wrapped(|ui| {
                o_tim(ui, &mut self.tim);
                ve_nut(ui, self);
                self.nut_mo_file(ui, pv);
            });
        }
    }

    fn nut_mo_file(&mut self, ui: &mut egui::Ui, pv: &mut Preview) {
        if ui
            .button(nhan_bt('\u{E8E5}', "Mở file"))
            .on_hover_text("Chọn một hoặc nhiều phim / bài nhạc để phát")
            .clicked()
        {
            self.mo_file(pv);
        }
    }

    fn mo_file(&mut self, pv: &mut Preview) {
        let mut duoi: Vec<&str> = DUOI_VIDEO.to_vec();
        duoi.extend(DUOI_NHAC);
        if let Some(ds) = rfd::FileDialog::new()
            .add_filter("Phim và nhạc", &duoi)
            .pick_files()
        {
            pv.phat_ds(&ds, 0);
        }
    }

    fn ve_noi_dung(&mut self, ui: &mut egui::Ui, pv: &mut Preview) {
        pv.ve_cai_dat(ui);
        let mut lenh = Vec::new();
        match self.muc {
            Muc::TrangChu => {
                ui.heading("Trang chủ");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Phương tiện gần đây").strong());
                    if !self.dl.gan_day.is_empty()
                        && ui
                            .small_button("Xóa hết gần đây")
                            .on_hover_text("Chỉ xóa danh sách gần đây, file trên ổ đĩa giữ nguyên")
                            .clicked()
                    {
                        self.dl.gan_day.clear();
                        self.luu();
                    }
                });
                let ds: Vec<PathBuf> = self
                    .dl
                    .gan_day
                    .iter()
                    .filter(|p| khop(p, &self.tim))
                    .cloned()
                    .collect();
                if ds.is_empty() {
                    ui.label(
                        RichText::new(
                            "Chưa có gì. Bấm \"Mở file\" hoặc vào Thư viện video để chọn phim.",
                        )
                        .color(kieu::CHU_MO),
                    );
                }
                self.luoi(ui, &ds, &mut lenh, true);
            }
            Muc::Video => {
                self.dau_thu_vien(ui, "Thư viện video");
                let ds: Vec<PathBuf> = self
                    .video
                    .iter()
                    .filter(|p| khop(p, &self.tim) && !self.dl.an.contains(p))
                    .cloned()
                    .collect();
                self.luoi(ui, &ds, &mut lenh, false);
            }
            Muc::Nhac => {
                self.dau_thu_vien(ui, "Thư viện nhạc");
                let ds: Vec<PathBuf> = self
                    .nhac
                    .iter()
                    .filter(|p| khop(p, &self.tim) && !self.dl.an.contains(p))
                    .cloned()
                    .collect();
                if !ds.is_empty() && ui.button("▶ Phát tất cả").clicked() {
                    lenh.push(Lenh::Phat(ds.clone(), 0));
                }
                self.danh_sach_dong(ui, &ds, &mut lenh, None);
            }
            Muc::HangCho => self.ve_hang_cho(ui, pv),
            Muc::DanhSach => self.ve_ds_phat(ui, &mut lenh),
        }
        for l in lenh {
            match l {
                Lenh::Phat(ds, i) => pv.phat_ds(&ds, i),
                Lenh::ThemHangCho(ds) => pv.them_hang_cho(&ds),
                Lenh::ThemVaoDs(i, p) => {
                    if let Some(d) = self.dl.ds_phat.get_mut(i) {
                        d.muc.push(p);
                        self.luu();
                    }
                }
                Lenh::BoKhoiGanDay(p) => {
                    self.dl.gan_day.retain(|x| *x != p);
                    self.luu();
                }
                Lenh::AnKhoiThuVien(p) => {
                    self.dl.gan_day.retain(|x| *x != p);
                    if !self.dl.an.contains(&p) {
                        self.dl.an.push(p);
                    }
                    self.luu();
                }
                Lenh::BoKhoiDs(d, i) => {
                    if let Some(d) = self.dl.ds_phat.get_mut(d) {
                        if i < d.muc.len() {
                            d.muc.remove(i);
                        }
                    }
                    self.luu();
                }
            }
        }
    }

    fn dau_thu_vien(&mut self, ui: &mut egui::Ui, tieu_de: &str) {
        ui.heading(tieu_de);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Thêm thư mục...").clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    if !self.dl.thu_muc.contains(&d) {
                        self.dl.thu_muc.push(d);
                        self.luu();
                    }
                    self.quet_lai();
                }
            }
            if ui.button("Quét lại").clicked() {
                self.quet_lai();
            }
            if self.quet.is_some() {
                ui.spinner();
                ui.label("Đang tìm phim...");
            }
            if !self.dl.an.is_empty()
                && ui
                    .button(format!("Hiện lại {} file đã ẩn", self.dl.an.len()))
                    .on_hover_text("Cho tất cả file đã bấm ✕ hiện lại trong thư viện")
                    .clicked()
            {
                self.dl.an.clear();
                self.luu();
            }
        });
        let mut bo = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Thư mục:").small().weak());
            for d in thu_muc_windows() {
                ui.label(RichText::new(d.display().to_string()).small().weak());
            }
            for (i, d) in self.dl.thu_muc.iter().enumerate() {
                ui.label(RichText::new(d.display().to_string()).small());
                if ui
                    .small_button("✕")
                    .on_hover_text("Bỏ thư mục này")
                    .clicked()
                {
                    bo = Some(i);
                }
            }
        });
        if let Some(i) = bo {
            self.dl.thu_muc.remove(i);
            self.luu();
            self.quet_lai();
        }
        ui.add_space(4.0);
    }

    /// Menu chuột phải chung cho một phim.
    fn menu(
        &self,
        r: &egui::Response,
        ds: &[PathBuf],
        i: usize,
        lenh: &mut Vec<Lenh>,
        gan_day: bool,
    ) {
        let p = &ds[i];
        r.context_menu(|ui| {
            if ui.button("Phát").clicked() {
                lenh.push(Lenh::Phat(ds.to_vec(), i));
                ui.close_menu();
            }
            if ui.button("Thêm vào hàng chờ").clicked() {
                lenh.push(Lenh::ThemHangCho(vec![p.clone()]));
                ui.close_menu();
            }
            ui.menu_button("Thêm vào danh sách phát", |ui| {
                if self.dl.ds_phat.is_empty() {
                    ui.label("Chưa có danh sách – tạo ở mục Danh sách phát");
                }
                for (k, d) in self.dl.ds_phat.iter().enumerate() {
                    if ui.button(&d.ten).clicked() {
                        lenh.push(Lenh::ThemVaoDs(k, p.clone()));
                        ui.close_menu();
                    }
                }
            });
            if ui.button("Mở thư mục chứa file").clicked() {
                crate::duong_dan::mo_explorer(p);
                ui.close_menu();
            }
            if gan_day && ui.button("Bỏ khỏi gần đây").clicked() {
                lenh.push(Lenh::BoKhoiGanDay(p.clone()));
                ui.close_menu();
            }
            if ui.button("Ẩn khỏi thư viện").clicked() {
                lenh.push(Lenh::AnKhoiThuVien(p.clone()));
                ui.close_menu();
            }
        });
    }

    /// Lưới ô ảnh thu nhỏ (bấm = phát, chuột phải = menu).
    fn luoi(&mut self, ui: &mut egui::Ui, ds: &[PathBuf], lenh: &mut Vec<Lenh>, gan_day: bool) {
        let w = 192.0;
        let kt = Vec2::new(w, w * 9.0 / 16.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
            for i in 0..ds.len().min(300) {
                let p = &ds[i];
                let anh = self.anh_cua(p);
                let r = ui
                    .allocate_ui(Vec2::new(w, kt.y + 40.0), |ui| {
                        ui.set_width(w);
                        ui.vertical(|ui| {
                            let (rect, r) = ui.allocate_exact_size(kt, egui::Sense::click());
                            let ve = ui.painter();
                            ve.rect_filled(rect, 6.0, Color32::from_rgb(38, 34, 48));
                            match &anh {
                                Some(t) => {
                                    egui::Image::new(t).corner_radius(6.0).paint_at(ui, rect);
                                }
                                None => {
                                    let ma = if la(p, &DUOI_NHAC) {
                                        '\u{E8D6}'
                                    } else {
                                        '\u{E714}'
                                    };
                                    ve.text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        ma,
                                        egui::FontId::new(34.0, kieu::bieu_tuong_ho()),
                                        kieu::CHU_MO,
                                    );
                                }
                            }
                            if r.hovered() {
                                ve.rect_stroke(
                                    rect,
                                    6.0,
                                    egui::Stroke::new(2.0_f32, kieu::CAM),
                                    egui::StrokeKind::Inside,
                                );
                                ve.circle_filled(
                                    rect.center(),
                                    22.0,
                                    Color32::from_black_alpha(170),
                                );
                                ve.text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    '\u{E768}',
                                    egui::FontId::new(20.0, kieu::bieu_tuong_ho()),
                                    Color32::WHITE,
                                );
                            }
                            // nút ✕ góc trên phải (chỉ hiện khi rê chuột vào ô); tạo sau ô nên nằm trên, bấm không phát phim
                            let mut bo = false;
                            if ui.rect_contains_pointer(rect) {
                                let o = egui::Rect::from_center_size(
                                    rect.right_top() + Vec2::new(-16.0, 16.0),
                                    Vec2::splat(24.0),
                                );
                                let rn = ui
                                    .interact(o, ui.id().with(("an_phim", i)), egui::Sense::click())
                                    .on_hover_text(if gan_day {
                                        "Bỏ khỏi gần đây"
                                    } else {
                                        "Ẩn khỏi thư viện (file trên ổ đĩa vẫn giữ nguyên)"
                                    });
                                let ve = ui.painter();
                                ve.circle_filled(
                                    o.center(),
                                    12.0,
                                    if rn.hovered() {
                                        Color32::from_rgb(200, 60, 60)
                                    } else {
                                        Color32::from_black_alpha(180)
                                    },
                                );
                                ve.text(
                                    o.center(),
                                    egui::Align2::CENTER_CENTER,
                                    '\u{E711}',
                                    egui::FontId::new(11.0, kieu::bieu_tuong_ho()),
                                    Color32::WHITE,
                                );
                                bo = rn.clicked();
                            }
                            ui.add(egui::Label::new(RichText::new(ten(p)).size(13.0)).truncate())
                                .on_hover_text(p.display().to_string());
                            (r, bo)
                        })
                        .inner
                    })
                    .inner;
                let (r, bo) = r;
                if bo {
                    lenh.push(if gan_day {
                        Lenh::BoKhoiGanDay(p.clone())
                    } else {
                        Lenh::AnKhoiThuVien(p.clone())
                    });
                } else if r.clicked() {
                    lenh.push(Lenh::Phat(ds.to_vec(), i));
                }
                self.menu(&r, ds, i, lenh, gan_day);
            }
        });
        if ds.len() > 300 {
            ui.label(
                RichText::new(format!(
                    "… còn {} file nữa – gõ vào ô Tìm kiếm để lọc",
                    ds.len() - 300
                ))
                .color(kieu::CHU_MO),
            );
        }
    }

    /// Danh sách dạng dòng (nhạc, danh sách phát).
    fn danh_sach_dong(
        &mut self,
        ui: &mut egui::Ui,
        ds: &[PathBuf],
        lenh: &mut Vec<Lenh>,
        trong_ds: Option<usize>,
    ) {
        for (i, p) in ds.iter().enumerate().take(1000) {
            ui.horizontal(|ui| {
                if nut_bt(ui, '\u{E768}', 14.0, "Phát") {
                    lenh.push(Lenh::Phat(ds.to_vec(), i));
                }
                let r = ui
                    .add(
                        egui::Label::new(ten(p))
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text(p.display().to_string());
                if r.double_clicked() {
                    lenh.push(Lenh::Phat(ds.to_vec(), i));
                }
                self.menu(&r, ds, i, lenh, false);
                match trong_ds {
                    Some(d) => {
                        if nut_bt(ui, '\u{E74D}', 13.0, "Bỏ khỏi danh sách") {
                            lenh.push(Lenh::BoKhoiDs(d, i));
                        }
                    }
                    None => {
                        if nut_bt(
                            ui,
                            '\u{E711}',
                            13.0,
                            "Ẩn khỏi thư viện (file trên ổ đĩa vẫn giữ nguyên)",
                        ) {
                            lenh.push(Lenh::AnKhoiThuVien(p.clone()));
                        }
                    }
                }
            });
        }
    }

    fn ve_hang_cho(&mut self, ui: &mut egui::Ui, pv: &mut Preview) {
        ui.heading("Hàng chờ phát");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Thêm file...").clicked() {
                let mut duoi: Vec<&str> = DUOI_VIDEO.to_vec();
                duoi.extend(DUOI_NHAC);
                if let Some(ds) = rfd::FileDialog::new()
                    .add_filter("Phim và nhạc", &duoi)
                    .pick_files()
                {
                    pv.them_hang_cho(&ds);
                }
            }
            if !pv.hang_cho.is_empty() && ui.button("Lưu thành danh sách phát").clicked() {
                let so = self.dl.ds_phat.len() + 1;
                self.dl.ds_phat.push(DanhSach {
                    ten: format!("Danh sách {so}"),
                    muc: pv.hang_cho.iter().map(|m| m.phim.clone()).collect(),
                });
                self.luu();
            }
        });
        if pv.hang_cho.is_empty() {
            ui.label(RichText::new("Hàng chờ trống.").color(kieu::CHU_MO));
            return;
        }
        let ds: Vec<PathBuf> = pv.hang_cho.iter().map(|m| m.phim.clone()).collect();
        let mut bo = None;
        let mut phat = None;
        for (i, p) in ds.iter().enumerate() {
            let dang = i == pv.vi_tri;
            ui.horizontal(|ui| {
                let ma = if dang { '\u{E767}' } else { '\u{E768}' };
                if nut_bt(ui, ma, 14.0, "Phát") {
                    phat = Some(i);
                }
                let chu = RichText::new(ten(p));
                let chu = if dang {
                    chu.color(kieu::CAM).strong()
                } else {
                    chu
                };
                if ui
                    .add(egui::Label::new(chu).truncate().sense(egui::Sense::click()))
                    .double_clicked()
                {
                    phat = Some(i);
                }
                if nut_bt(ui, '\u{E74D}', 13.0, "Bỏ khỏi hàng chờ") {
                    bo = Some(i);
                }
            });
        }
        if let Some(i) = phat {
            pv.phat_ds(&ds, i);
        }
        if let Some(i) = bo {
            pv.xoa_hang_cho(i);
        }
    }

    fn ve_ds_phat(&mut self, ui: &mut egui::Ui, lenh: &mut Vec<Lenh>) {
        ui.heading("Danh sách phát");
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.ten_ds_moi)
                    .hint_text("Tên danh sách mới")
                    .desired_width(200.0),
            );
            if ui
                .add_enabled(!self.ten_ds_moi.trim().is_empty(), egui::Button::new("Tạo"))
                .clicked()
            {
                self.dl.ds_phat.push(DanhSach {
                    ten: self.ten_ds_moi.trim().to_string(),
                    muc: Vec::new(),
                });
                self.ten_ds_moi.clear();
                self.ds_chon = self.dl.ds_phat.len() - 1;
                self.luu();
            }
        });
        if self.dl.ds_phat.is_empty() {
            ui.label(
                RichText::new("Chưa có danh sách phát. Gõ tên rồi bấm Tạo, sau đó chuột phải vào phim → Thêm vào danh sách phát.")
                    .color(kieu::CHU_MO),
            );
            return;
        }
        self.ds_chon = self.ds_chon.min(self.dl.ds_phat.len() - 1);
        ui.horizontal_wrapped(|ui| {
            for (i, d) in self.dl.ds_phat.iter().enumerate() {
                if ui
                    .selectable_label(self.ds_chon == i, format!("{} ({})", d.ten, d.muc.len()))
                    .clicked()
                {
                    self.ds_chon = i;
                }
            }
        });
        ui.separator();
        let i = self.ds_chon;
        let ds = self.dl.ds_phat[i].muc.clone();
        let mut xoa = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!ds.is_empty(), egui::Button::new("▶ Phát tất cả"))
                .clicked()
            {
                lenh.push(Lenh::Phat(ds.clone(), 0));
            }
            if ui
                .add_enabled(!ds.is_empty(), egui::Button::new("Thêm vào hàng chờ"))
                .clicked()
            {
                lenh.push(Lenh::ThemHangCho(ds.clone()));
            }
            if ui.button("Thêm file...").clicked() {
                let mut duoi: Vec<&str> = DUOI_VIDEO.to_vec();
                duoi.extend(DUOI_NHAC);
                if let Some(moi) = rfd::FileDialog::new()
                    .add_filter("Phim và nhạc", &duoi)
                    .pick_files()
                {
                    self.dl.ds_phat[i].muc.extend(moi);
                    self.luu();
                }
            }
            if ui.button("Xóa danh sách").clicked() {
                xoa = true;
            }
        });
        if xoa {
            self.dl.ds_phat.remove(i);
            self.luu();
            return;
        }
        self.danh_sach_dong(ui, &ds, lenh, Some(i));
    }

    /// Thanh phát nhỏ ở đáy app (giống Media Player): tên phim, thanh tua, nút điều khiển, âm lượng.
    pub fn ve_thanh_mini(&mut self, ui: &mut egui::Ui, pv: &mut Preview) {
        let Some(m) = pv.dang_phat().map(|m| m.phim.clone()) else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Chưa phát gì – chọn phim trong thư viện hoặc bấm Mở file.")
                        .color(kieu::CHU_MO),
                );
            });
            return;
        };
        let tt = pv.trang_thai().unwrap_or_default();
        let dang_mo = pv.dang_mo();
        // thanh tua mảnh, giờ ở hai đầu
        ui.horizontal(|ui| {
            ui.label(RichText::new(gio(self.keo.unwrap_or(tt.pos))).small());
            let w = (ui.available_width() - 60.0).max(80.0);
            let mut v = self.keo.unwrap_or(tt.pos);
            ui.spacing_mut().slider_width = w;
            let r = ui.add_enabled(
                dang_mo && tt.dur > 0.0,
                egui::Slider::new(&mut v, 0.0..=tt.dur.max(1.0))
                    .show_value(false)
                    .trailing_fill(true),
            );
            if r.dragged() || r.changed() {
                self.keo = Some(v);
            }
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                pv.tua(v);
                self.keo = None;
            }
            ui.label(RichText::new(gio(tt.dur)).small());
        });
        ui.horizontal_wrapped(|ui| {
            // tên phim (bấm = đưa cửa sổ phim lên)
            let anh = self.anh_cua(&m);
            if let Some(t) = anh {
                let r = ui.add(
                    egui::Image::new(&t)
                        .fit_to_exact_size(Vec2::new(64.0, 36.0))
                        .corner_radius(4.0)
                        .sense(egui::Sense::click()),
                );
                if r.clicked() {
                    pv.hien_cua_so();
                }
            }
            if ui
                .add(
                    egui::Label::new(RichText::new(ten(&m)).strong())
                        .truncate()
                        .sense(egui::Sense::click()),
                )
                .on_hover_text("Bấm để đưa cửa sổ phim lên")
                .clicked()
            {
                pv.hien_cua_so();
            }
            ui.add_space(12.0);
            for n in [Nut::Tron, Nut::Truoc, Nut::Lui10] {
                let mau = match n {
                    Nut::Tron if tt.tron => kieu::CAM,
                    _ => kieu::CHU,
                };
                if ui
                    .add(
                        egui::Button::new(
                            bieu_tuong(crate::video_preview::ma_bieu_tuong(n, &tt), 16.0)
                                .color(mau),
                        )
                        .frame(false),
                    )
                    .on_hover_text(crate::video_preview::ten_nut(n))
                    .clicked()
                {
                    pv.bam(n);
                }
            }
            // nút Phát tròn lớn
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::click());
            let ve = ui.painter();
            ve.circle_filled(rect.center(), 19.0, Color32::from_rgb(40, 40, 46));
            ve.circle_stroke(rect.center(), 19.0, egui::Stroke::new(2.0_f32, kieu::CAM));
            let ma = if dang_mo && !tt.eof {
                crate::video_preview::ma_bieu_tuong(Nut::Phat, &tt)
            } else {
                '\u{E768}'
            };
            ve.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                ma,
                egui::FontId::new(18.0, kieu::bieu_tuong_ho()),
                Color32::WHITE,
            );
            if r.on_hover_text(crate::video_preview::ten_nut(Nut::Phat))
                .clicked()
            {
                pv.bam(Nut::Phat);
            }
            for n in [Nut::Toi30, Nut::Sau, Nut::Lap] {
                let mau = match n {
                    Nut::Lap if tt.lap > 0 => kieu::CAM,
                    _ => kieu::CHU,
                };
                if ui
                    .add(
                        egui::Button::new(
                            bieu_tuong(crate::video_preview::ma_bieu_tuong(n, &tt), 16.0)
                                .color(mau),
                        )
                        .frame(false),
                    )
                    .on_hover_text(crate::video_preview::ten_nut(n))
                    .clicked()
                {
                    pv.bam(n);
                }
            }
            ui.add_space(12.0);
            let ma_loa = crate::video_preview::ma_bieu_tuong(Nut::AmLuong, &tt);
            ui.label(bieu_tuong(ma_loa, 16.0));
            let mut vol = tt.vol;
            ui.spacing_mut().slider_width = 90.0;
            if ui
                .add_enabled(
                    dang_mo,
                    egui::Slider::new(&mut vol, 0.0..=200.0).show_value(false),
                )
                .changed()
            {
                pv.am_luong(vol);
            }
            for n in [Nut::ToanMan, Nut::ThuNho] {
                if ui
                    .add_enabled(
                        dang_mo,
                        egui::Button::new(bieu_tuong(
                            crate::video_preview::ma_bieu_tuong(n, &tt),
                            16.0,
                        ))
                        .frame(false),
                    )
                    .on_hover_text(crate::video_preview::ten_nut(n))
                    .clicked()
                {
                    pv.bam(n);
                }
            }
        });
        if dang_mo {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loc_file_va_gio() {
        assert!(la(Path::new("a/B.MKV"), &DUOI_VIDEO));
        assert!(!la(Path::new("a/b.txt"), &DUOI_VIDEO));
        assert!(la(Path::new("x.flac"), &DUOI_NHAC));
        assert!(khop(Path::new("D:/phim/Iron Man.mkv"), "iron"));
        assert!(!khop(Path::new("D:/phim/Iron Man.mkv"), "batman"));
        assert_eq!(gio(65.0), "1:05");
        assert_eq!(gio(3725.0), "1:02:05");
    }
}
