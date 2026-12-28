//! Cắt, xuất và ghép video bằng FFmpeg, không chạy shell.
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
pub fn tim_ffmpeg() -> PathBuf {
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

/// Một đoạn trong danh sách cắt / ghép. Mốc để trống = từ đầu / tới cuối video.
#[derive(Clone)]
struct Doan {
    path: PathBuf,
    tu: String,
    den: String,
}

/// Đoạn đã kiểm: file, giây bắt đầu, độ dài (giây).
type Cat = (PathBuf, Option<f64>, Option<f64>);

impl Doan {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            tu: String::new(),
            den: String::new(),
        }
    }
    fn ten(&self) -> String {
        self.path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }
    fn kiem(&self) -> Result<Cat, String> {
        let tu = doc_moc(&self.tu).map_err(|e| format!("{}: mốc đầu {e}", self.ten()))?;
        let den = doc_moc(&self.den).map_err(|e| format!("{}: mốc cuối {e}", self.ten()))?;
        let bat_dau = tu.filter(|t| *t > 0.0);
        if let Some(b) = den {
            if b <= tu.unwrap_or(0.0) {
                return Err(format!("{}: mốc cuối phải sau mốc đầu", self.ten()));
            }
        }
        Ok((
            self.path.clone(),
            bat_dau,
            den.map(|b| b - bat_dau.unwrap_or(0.0)),
        ))
    }
}

/// Đọc mốc thời gian: "75", "1:15", "00:01:15.5" (dấu phẩy thập phân cũng được). Trống = None.
pub fn doc_moc(s: &str) -> Result<Option<f64>, String> {
    let s = s.trim().replace(',', ".");
    if s.is_empty() {
        return Ok(None);
    }
    let phan: Vec<&str> = s.split(':').collect();
    let sai = || format!("\"{s}\" không đúng dạng giờ:phút:giây");
    if phan.len() > 3 {
        return Err(sai());
    }
    let mut t = 0.0;
    for (i, p) in phan.iter().enumerate() {
        let p = p.trim();
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Err(sai());
        }
        let v: f64 = p.parse().map_err(|_| sai())?;
        // phần đứng sau dấu ':' là phút / giây nên phải < 60; chỉ giây mới có phần lẻ
        if (i > 0 && v >= 60.0) || (i + 1 < phan.len() && p.contains('.')) {
            return Err(sai());
        }
        t = t * 60.0 + v;
    }
    Ok(Some(t))
}

/// Ghi mốc dạng 00:01:15.500.
pub fn ghi_moc(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

#[derive(Clone, Copy)]
struct TuyChon {
    encoder: usize,
    mp4: bool,
    normalized: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StudioPane {
    DanhSachDoan,
    XuatVaMaHoa,
    TienTrinh,
}

fn tao_cay_studio() -> egui_tiles::Tree<StudioPane> {
    let mut tiles = egui_tiles::Tiles::default();
    let trai = tiles.insert_pane(StudioPane::DanhSachDoan);
    let phai_tren = tiles.insert_pane(StudioPane::XuatVaMaHoa);
    let phai_duoi = tiles.insert_pane(StudioPane::TienTrinh);

    let mut cot_phai = egui_tiles::Linear::new(
        egui_tiles::LinearDir::Vertical,
        vec![phai_tren, phai_duoi],
    );
    cot_phai.shares.set_share(phai_tren, 0.65);
    cot_phai.shares.set_share(phai_duoi, 0.35);
    let phai = tiles.insert_container(cot_phai);

    let mut goc = egui_tiles::Linear::new(
        egui_tiles::LinearDir::Horizontal,
        vec![trai, phai],
    );
    goc.shares.set_share(trai, 0.62);
    goc.shares.set_share(phai, 0.38);
    let root = tiles.insert_container(goc);

    egui_tiles::Tree::new("video_studio_tiles", root, tiles)
}

pub struct Studio {
    files: Vec<Doan>,
    status: Arc<Mutex<String>>,
    busy: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    soft: bool,
    encoder: usize,
    mp4: bool,
    normalized: bool,
    tree: egui_tiles::Tree<StudioPane>,
}

impl Default for Studio {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            status: Arc::new(Mutex::new(String::new())),
            busy: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            soft: false,
            encoder: 0,
            mp4: false,
            normalized: false,
            tree: tao_cay_studio(),
        }
    }
}

struct StudioBehavior<'a> {
    files: &'a mut Vec<Doan>,
    status: &'a Arc<Mutex<String>>,
    busy: &'a Arc<AtomicBool>,
    cancel: &'a Arc<AtomicBool>,
    soft: &'a mut bool,
    encoder: &'a mut usize,
    mp4: &'a mut bool,
    normalized: &'a mut bool,
    video: Option<&'a std::path::Path>,
    sub: Option<&'a std::path::Path>,
    dang_phat: Option<(&'a std::path::Path, f64)>,
    lenh: Option<StudioLenh>,
}

enum StudioLenh {
    XuatHienTai,
    GhepVideo,
    XuatTungDoan,
}

impl egui_tiles::Behavior<StudioPane> for StudioBehavior<'_> {
    fn tab_title_for_pane(&mut self, pane: &StudioPane) -> egui::WidgetText {
        let s = match pane {
            StudioPane::DanhSachDoan => "🎬  Danh sách đoạn cắt / ghép",
            StudioPane::XuatVaMaHoa => "⚙  Xuất & Bộ mã hóa",
            StudioPane::TienTrinh => "📋  Trạng thái & Nguồn",
        };
        crate::kieu::dam(s).size(12.5).into()
    }

    fn tab_bar_height(&self, _style: &egui::Style) -> f32 {
        28.0
    }

    fn gap_width(&self, _style: &egui::Style) -> f32 {
        4.0
    }

    fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
        egui_tiles::SimplificationOptions {
            all_panes_must_have_tabs: true,
            ..Default::default()
        }
    }

    fn tab_bar_color(&self, _visuals: &egui::Visuals) -> egui::Color32 {
        crate::kieu::NEN
    }

    fn tab_bg_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<StudioPane>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> egui::Color32 {
        if state.active {
            crate::kieu::NEN_THE
        } else {
            egui::Color32::TRANSPARENT
        }
    }

    fn tab_outline_stroke(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<StudioPane>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> egui::Stroke {
        if state.active {
            egui::Stroke::new(1.0_f32, crate::kieu::VIEN)
        } else {
            egui::Stroke::NONE
        }
    }

    fn tab_bar_hline_stroke(&self, _visuals: &egui::Visuals) -> egui::Stroke {
        egui::Stroke::new(1.0_f32, crate::kieu::VIEN)
    }

    fn tab_text_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<StudioPane>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> egui::Color32 {
        if state.active {
            crate::kieu::CHU
        } else {
            crate::kieu::CHU_MO
        }
    }

    fn resize_stroke(
        &self,
        style: &egui::Style,
        resize_state: egui_tiles::ResizeState,
    ) -> egui::Stroke {
        match resize_state {
            egui_tiles::ResizeState::Idle => {
                egui::Stroke::new(self.gap_width(style), crate::kieu::NEN)
            }
            egui_tiles::ResizeState::Hovering => {
                egui::Stroke::new(2.0_f32, crate::kieu::a(crate::kieu::CYAN, 180))
            }
            egui_tiles::ResizeState::Dragging => egui::Stroke::new(2.0_f32, crate::kieu::CYAN),
        }
    }

    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile_id: egui_tiles::TileId,
        pane: &mut StudioPane,
    ) -> egui_tiles::UiResponse {
        use crate::kieu as k;
        let busy = self.busy.load(Ordering::SeqCst);
        egui::Frame::NONE
            .fill(k::NEN_THE)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("studio_pane_scroll", *pane as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match pane {
                        StudioPane::DanhSachDoan => {
                            ui.add_enabled_ui(!busy, |ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "Mỗi dòng là một đoạn. Để trống ô Từ / Đến là lấy từ đầu / tới cuối video. Mốc ghi giờ:phút:giây (vd 1:05 hoặc 00:01:05.5). Bấm \"Tách thêm đoạn\" để cắt nhiều đoạn từ cùng một video.",
                                    )
                                    .size(12.5)
                                    .color(k::CHU_MO),
                                );
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if k::pill(ui, "Thêm video…", k::CYAN, true).clicked() {
                                        if let Some(paths) = rfd::FileDialog::new()
                                            .add_filter(
                                                "Video",
                                                &["mp4", "mkv", "mov", "avi", "webm", "ts", "m2ts"],
                                            )
                                            .pick_files()
                                        {
                                            self.files.extend(paths.into_iter().map(Doan::new));
                                        }
                                    }
                                    if k::pill_phu(
                                        ui,
                                        "Thêm video đang phát",
                                        self.dang_phat.is_some(),
                                    )
                                    .on_disabled_hover_text(
                                        "Mở một video trong Trình phát video trước",
                                    )
                                    .clicked()
                                    {
                                        if let Some((p, _)) = self.dang_phat {
                                            self.files.push(Doan::new(p.to_owned()));
                                        }
                                    }
                                    if !self.files.is_empty()
                                        && k::pill_nguy_hiem(ui, "Xóa hết", true).clicked()
                                    {
                                        self.files.clear();
                                    }
                                });
                                ui.add_space(8.0);
                                if self.files.is_empty() {
                                    egui::Frame::NONE
                                        .fill(k::NEN_BEN)
                                        .stroke(egui::Stroke::new(1.0_f32, k::VIEN))
                                        .corner_radius(egui::CornerRadius::same(6))
                                        .inner_margin(egui::Margin::same(14))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                egui::RichText::new(
                                                    "Chưa có đoạn video nào. Bấm \"Thêm video…\" hoặc \"Thêm video đang phát\" để bắt đầu.",
                                                )
                                                .color(k::CHU_MO),
                                            );
                                        });
                                }
                                let mut action = None;
                                let n = self.files.len();
                                for (i, d) in self.files.iter_mut().enumerate() {
                                    let pos = self
                                        .dang_phat
                                        .filter(|(p, _)| *p == d.path)
                                        .map(|(_, t)| t);
                                    egui::Frame::NONE
                                        .fill(if i % 2 == 0 {
                                            k::NEN_BEN
                                        } else {
                                            egui::Color32::from_rgb(22, 22, 25)
                                        })
                                        .stroke(egui::Stroke::new(1.0_f32, k::VIEN))
                                        .corner_radius(egui::CornerRadius::same(5))
                                        .inner_margin(egui::Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    k::dam(format!("{}. {}", i + 1, d.ten()))
                                                        .size(13.0),
                                                )
                                                .on_hover_text(d.path.display().to_string());
                                                ui.label(
                                                    egui::RichText::new("Từ")
                                                        .size(12.5)
                                                        .color(k::CHU_MO),
                                                );
                                                ui.add(
                                                    egui::TextEdit::singleline(&mut d.tu)
                                                        .desired_width(92.0)
                                                        .hint_text("đầu"),
                                                );
                                                if let Some(t) = pos {
                                                    if ui
                                                        .small_button("Lấy mốc")
                                                        .on_hover_text(
                                                            "Đặt mốc đầu = vị trí đang phát",
                                                        )
                                                        .clicked()
                                                    {
                                                        d.tu = ghi_moc(t);
                                                    }
                                                }
                                                ui.label(
                                                    egui::RichText::new("Đến")
                                                        .size(12.5)
                                                        .color(k::CHU_MO),
                                                );
                                                ui.add(
                                                    egui::TextEdit::singleline(&mut d.den)
                                                        .desired_width(92.0)
                                                        .hint_text("cuối"),
                                                );
                                                if let Some(t) = pos {
                                                    if ui
                                                        .small_button("Lấy mốc")
                                                        .on_hover_text(
                                                            "Đặt mốc cuối = vị trí đang phát",
                                                        )
                                                        .clicked()
                                                    {
                                                        d.den = ghi_moc(t);
                                                    }
                                                }
                                                if i > 0 && ui.small_button("↑").clicked() {
                                                    action = Some((i, 0));
                                                }
                                                if i + 1 < n && ui.small_button("↓").clicked() {
                                                    action = Some((i, 1));
                                                }
                                                if ui.small_button("Tách thêm đoạn").clicked() {
                                                    action = Some((i, 3));
                                                }
                                                if ui.small_button("Xóa").clicked() {
                                                    action = Some((i, 2));
                                                }
                                                if let Err(e) = d.kiem() {
                                                    ui.colored_label(k::LOI_CHU, e);
                                                }
                                            });
                                        });
                                    ui.add_space(4.0);
                                }
                                if let Some((i, a)) = action {
                                    match a {
                                        0 => self.files.swap(i, i - 1),
                                        1 => self.files.swap(i, i + 1),
                                        3 => {
                                            let mut d = Doan::new(self.files[i].path.clone());
                                            d.tu = self.files[i].den.clone();
                                            self.files.insert(i + 1, d);
                                        }
                                        _ => {
                                            self.files.remove(i);
                                        }
                                    }
                                }
                            });
                        }
                        StudioPane::XuatVaMaHoa => {
                            let n = self.files.len();
                            ui.add_enabled_ui(!busy, |ui| {
                                k::cong_tac(ui, self.soft, "Đính kèm phụ đề SRT");
                                ui.add_space(4.0);
                                k::cong_tac(ui, self.mp4, "Xuất MP4 (bỏ chọn: MKV)");
                                ui.add_space(4.0);
                                k::cong_tac(
                                    ui,
                                    self.normalized,
                                    "Chuẩn hóa video khác định dạng (1080p, 30 fps)",
                                );
                                ui.add_space(8.0);
                                const KIEU: [&str; 5] = [
                                    "Giữ nguyên codec",
                                    "H.264 CPU",
                                    "H.264 NVIDIA",
                                    "H.265 CPU",
                                    "H.265 NVIDIA",
                                ];
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Bộ mã hóa:")
                                            .size(13.0)
                                            .color(k::CHU_PHU),
                                    );
                                    egui::ComboBox::from_id_salt("video_encoder")
                                        .selected_text(KIEU[*self.encoder])
                                        .width(180.0)
                                        .show_ui(ui, |ui| {
                                            for (i, label) in KIEU.iter().enumerate() {
                                                ui.selectable_value(self.encoder, i, *label);
                                            }
                                        });
                                });
                                if *self.encoder == 0 {
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(
                                            "Giữ nguyên codec: xuất rất nhanh, nhưng chỗ cắt rơi vào khung khóa gần nhất (có thể lệch vài giây). Cần cắt đúng từng khung hình thì chọn H.264 / H.265.",
                                        )
                                        .size(12.0)
                                        .color(k::CHU_MO),
                                    );
                                }
                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    if k::pill(
                                        ui,
                                        "Xuất video hiện tại",
                                        k::XANH,
                                        self.video.is_some(),
                                    )
                                    .clicked()
                                    {
                                        self.lenh = Some(StudioLenh::XuatHienTai);
                                    }
                                    if k::pill(ui, "Ghép thành một video", k::OK, n > 1).clicked() {
                                        self.lenh = Some(StudioLenh::GhepVideo);
                                    }
                                    if k::pill_phu(ui, "Xuất từng đoạn ra thư mục…", n > 0).clicked()
                                    {
                                        self.lenh = Some(StudioLenh::XuatTungDoan);
                                    }
                                });
                            });
                        }
                        StudioPane::TienTrinh => {
                            if let Some(p) = self.video {
                                ui.label(
                                    egui::RichText::new(format!("Video hiện tại: {}", p.display()))
                                        .size(12.5)
                                        .color(k::CHU_PHU),
                                );
                            } else {
                                ui.label(
                                    egui::RichText::new("Video hiện tại: (chưa chọn)")
                                        .size(12.5)
                                        .color(k::CHU_MO),
                                );
                            }
                            if let Some(s) = self.sub {
                                ui.label(
                                    egui::RichText::new(format!("Phụ đề SRT: {}", s.display()))
                                        .size(12.5)
                                        .color(k::CHU_PHU),
                                );
                            }
                            if let Some((p, t)) = self.dang_phat {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Đang phát: {} ({})",
                                        p.file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_default(),
                                        ghi_moc(t)
                                    ))
                                    .family(egui::FontFamily::Monospace)
                                    .size(12.0)
                                    .color(k::CYAN),
                                );
                            }
                            ui.add_space(8.0);
                            if busy {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    if k::pill_nguy_hiem(ui, "Hủy xử lý", true).clicked() {
                                        self.cancel.store(true, Ordering::SeqCst);
                                    }
                                });
                                ui.ctx()
                                    .request_repaint_after(std::time::Duration::from_millis(200));
                            }
                            let st = self.status.lock().unwrap().clone();
                            if !st.is_empty() {
                                ui.add_space(4.0);
                                let mau = if st.starts_with("Lỗi") {
                                    k::LOI_CHU
                                } else if st.starts_with("Đã xuất") {
                                    k::OK
                                } else {
                                    k::CHU
                                };
                                ui.label(egui::RichText::new(st).size(12.5).color(mau));
                            }
                        }
                    });
            });
        egui_tiles::UiResponse::None
    }
}

impl Studio {
    /// `dang_phat`: phim đang mở trong trình phát + vị trí (giây), để lấy mốc cắt.
    pub fn ve(
        &mut self,
        ui: &mut egui::Ui,
        video: Option<&std::path::Path>,
        sub: Option<&std::path::Path>,
        dang_phat: Option<(&std::path::Path, f64)>,
    ) {
        use crate::kieu as k;
        ui.horizontal(|ui| {
            ui.label(k::dam("Cắt và ghép video").size(18.0).color(k::CHU));
            ui.label(
                egui::RichText::new("• Kéo tab để chia khung hoặc gộp tab")
                    .size(12.0)
                    .color(k::CHU_MO),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if k::pill_phu(ui, "↺ Đặt lại bố cục", true).clicked() {
                    self.tree = tao_cay_studio();
                }
            });
        });
        ui.add_space(6.0);

        let mut behavior = StudioBehavior {
            files: &mut self.files,
            status: &self.status,
            busy: &self.busy,
            cancel: &self.cancel,
            soft: &mut self.soft,
            encoder: &mut self.encoder,
            mp4: &mut self.mp4,
            normalized: &mut self.normalized,
            video,
            sub,
            dang_phat,
            lenh: None,
        };
        self.tree.ui(&mut behavior, ui);
        let lenh = behavior.lenh.take();
        drop(behavior);

        match lenh {
            Some(StudioLenh::XuatHienTai) => {
                if let Some(p) = video {
                    let s = if self.soft {
                        sub.map(|s| s.to_owned())
                    } else {
                        None
                    };
                    self.start(vec![(p.to_owned(), None, None)], s, false);
                }
            }
            Some(StudioLenh::GhepVideo) => {
                if let Some(ds) = self.kiem_het() {
                    self.start(ds, None, true);
                }
            }
            Some(StudioLenh::XuatTungDoan) => {
                if let Some(ds) = self.kiem_het() {
                    self.xuat_tung_doan(ds);
                }
            }
            None => {}
        }
    }

    fn kiem_het(&self) -> Option<Vec<Cat>> {
        match self.files.iter().map(Doan::kiem).collect() {
            Ok(v) => Some(v),
            Err(e) => {
                *self.status.lock().unwrap() = format!("Lỗi: {e}");
                None
            }
        }
    }

    fn tuy_chon(&self, merge: bool) -> TuyChon {
        let normalized = merge && self.normalized;
        TuyChon {
            encoder: if normalized && self.encoder == 0 {
                1
            } else {
                self.encoder
            },
            mp4: self.mp4,
            normalized,
        }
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
    /// Phim đã thuyết minh cũng xuất qua đây để có đủ giọng Việt + phụ đề Việt.
    pub fn xuat_nhanh(&self, video: &std::path::Path, srt: &std::path::Path, thu_muc: PathBuf) {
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
                    crate::phu_de_phim::srt_sang_ass(&srt_txt, None),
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
                let vf = "subtitles=sub.ass";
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
                    .args(["-map", "0:v:0", "-map", "0:a?", "-vf", vf])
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

    fn start(&self, files: Vec<Cat>, sub: Option<PathBuf>, merge: bool) {
        let ext = if self.mp4 { "mp4" } else { "mkv" };
        let name = format!("video.{ext}");
        let Some(out) = crate::duong_dan::chon_file_luu(
            "Lưu video xuất (nên chọn ổ D: / E:)",
            &name,
            ("Video", &[ext]),
            false,
            "Xuất file video",
        ) else {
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
        let o = self.tuy_chon(merge);
        let (busy, cancel, status) = (self.busy.clone(), self.cancel.clone(), self.status.clone());
        cancel.store(false, Ordering::SeqCst);
        busy.store(true, Ordering::SeqCst);
        *status.lock().unwrap() = "Đang xử lý video…".into();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                let exe = tim_ffmpeg();
                anyhow::ensure!(exe.is_file(), "Thiếu FFmpeg: {}", exe.display());
                let (cmd, list) = dung_lenh(&exe, &files, sub.as_deref(), merge, o, &out)?;
                let result = chay(cmd, &cancel);
                if let Some(p) = list {
                    let _ = std::fs::remove_file(p);
                }
                if result.is_err() {
                    // file do chính lần này tạo ra (đã kiểm chưa có trước đó)
                    let _ = std::fs::remove_file(&out);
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

    /// Mỗi đoạn thành một file riêng `<tên>_doan<N>.<đuôi>` trong thư mục người dùng chọn.
    fn xuat_tung_doan(&self, ds: Vec<Cat>) {
        let Some(thu_muc) = crate::duong_dan::chon_thu_muc_xuat(
            "Chọn thư mục xuất từng đoạn video (nên chọn ổ D: / E:)",
            None,
            false,
            "Xuất từng đoạn video",
        ) else {
            return;
        };
        let ext = if self.mp4 { "mp4" } else { "mkv" };
        let o = self.tuy_chon(false);
        let (busy, cancel, status) = (self.busy.clone(), self.cancel.clone(), self.status.clone());
        cancel.store(false, Ordering::SeqCst);
        busy.store(true, Ordering::SeqCst);
        *status.lock().unwrap() = "Đang cắt video…".into();
        std::thread::spawn(move || {
            let tong = ds.len();
            let result = (|| -> anyhow::Result<()> {
                let exe = tim_ffmpeg();
                anyhow::ensure!(exe.is_file(), "Thiếu FFmpeg: {}", exe.display());
                for (i, c) in ds.iter().enumerate() {
                    *status.lock().unwrap() = format!("Đang cắt đoạn {}/{tong}…", i + 1);
                    let ten =
                        c.0.file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "video".into());
                    let mut out = thu_muc.join(format!("{ten}_doan{}.{ext}", i + 1));
                    let mut k = 2;
                    while out.exists() {
                        out = thu_muc.join(format!("{ten}_doan{}_{k}.{ext}", i + 1));
                        k += 1;
                    }
                    let (cmd, _) = dung_lenh(&exe, std::slice::from_ref(c), None, false, o, &out)?;
                    if let Err(e) = chay(cmd, &cancel) {
                        let _ = std::fs::remove_file(&out);
                        anyhow::bail!("đoạn {}: {e}", i + 1);
                    }
                }
                Ok(())
            })();
            *status.lock().unwrap() = match result {
                Ok(()) => format!("Đã xuất {tong} đoạn vào: {}", thu_muc.display()),
                Err(e) => format!("Lỗi: {e}"),
            };
            busy.store(false, Ordering::SeqCst);
        });
    }
}

fn giay(t: f64) -> String {
    format!("{t:.3}")
}

/// Thêm `-ss` / `-t` (tùy chọn đầu vào, cắt ngay khi đọc) rồi `-i`.
fn them_dau_vao(cmd: &mut Command, c: &Cat) {
    if let Some(s) = c.1 {
        cmd.arg("-ss").arg(giay(s));
    }
    if let Some(d) = c.2 {
        cmd.arg("-t").arg(giay(d));
    }
    cmd.arg("-i").arg(&c.0);
}

/// Dựng lệnh FFmpeg; trả thêm file danh sách ghép tạm (nếu có) để xóa sau.
fn dung_lenh(
    exe: &std::path::Path,
    files: &[Cat],
    sub: Option<&std::path::Path>,
    merge: bool,
    o: TuyChon,
    out: &std::path::Path,
) -> anyhow::Result<(Command, Option<PathBuf>)> {
    let mut cmd = Command::new(exe);
    cmd.creation_flags(0x08000000)
        .args(["-nostdin", "-n", "-v", "error"]);
    // Nén lại mà có cắt: ghép bằng bộ lọc concat để chỗ cắt đúng khung hình
    // (concat demuxer nén lại vẫn dính vài khung trước mốc đầu).
    let co_cat = files.iter().any(|c| c.1.is_some() || c.2.is_some());
    let loc = merge && (o.normalized || (o.encoder != 0 && co_cat));
    let list = if loc {
        // Each input must have video and audio; absent audio is reported by FFmpeg.
        for c in files {
            them_dau_vao(&mut cmd, c);
        }
        let mut graph = String::new();
        let khung = if o.normalized {
            "scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30,"
        } else {
            ""
        };
        for i in 0..files.len() {
            graph.push_str(&format!("[{i}:v:0]{khung}format=yuv420p,setpts=PTS-STARTPTS[v{i}];[{i}:a:0]aresample=48000,aformat=channel_layouts=stereo,asetpts=PTS-STARTPTS[a{i}];"));
        }
        for i in 0..files.len() {
            graph.push_str(&format!("[v{i}][a{i}]"));
        }
        graph.push_str(&format!("concat=n={}:v=1:a=1[vout][aout]", files.len()));
        cmd.arg("-filter_complex").arg(graph);
        None
    } else if merge {
        // Ghép nhanh bằng concat demuxer; đường dẫn được kiểm tra và escape theo cú pháp FFmpeg.
        let mut list = String::from("ffconcat version 1.0\n");
        for (p, bat_dau, do_dai) in files {
            let p = p.canonicalize()?;
            let s = p
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("Đường dẫn không hợp lệ"))?;
            anyhow::ensure!(!s.contains(['\r', '\n']), "Tên file không hợp lệ");
            let s = s.strip_prefix(r"\\?\").unwrap_or(s).replace('\\', "/");
            list.push_str(&format!("file '{}'\n", s.replace('\'', "'\\''")));
            if let Some(b) = bat_dau {
                list.push_str(&format!("inpoint {}\n", giay(*b)));
            }
            if let Some(d) = do_dai {
                list.push_str(&format!("outpoint {}\n", giay(bat_dau.unwrap_or(0.0) + d)));
            }
        }
        let mut p = out.to_owned();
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
        them_dau_vao(&mut cmd, &files[0]);
        None
    };
    if loc {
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
    if o.encoder == 0 {
        cmd.args(["-c", "copy"]);
    } else {
        let codec = ["copy", "libx264", "h264_nvenc", "libx265", "hevc_nvenc"][o.encoder];
        cmd.args([
            "-c:v", codec, "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k",
        ]);
    }
    if o.mp4 {
        cmd.args(["-c:s", "mov_text", "-movflags", "+faststart"]);
    }
    cmd.arg(out).stdout(Stdio::null()).stderr(Stdio::piped());
    Ok((cmd, list))
}

fn chay(mut cmd: Command, cancel: &AtomicBool) -> anyhow::Result<()> {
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
            return Ok(());
        }
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            anyhow::bail!("Đã hủy.");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_moc_cac_dang() {
        assert_eq!(doc_moc(""), Ok(None));
        assert_eq!(doc_moc(" 75 "), Ok(Some(75.0)));
        assert_eq!(doc_moc("1:15"), Ok(Some(75.0)));
        assert_eq!(doc_moc("01:01:15,5"), Ok(Some(3675.5)));
        assert_eq!(doc_moc("90:00"), Ok(Some(5400.0)));
        for sai in ["1:60", "a", "-5", "1::2", "1:2:3:4", "1.5:10", "inf", "1e3"] {
            assert!(doc_moc(sai).is_err(), "{sai}");
        }
    }

    #[test]
    fn ghi_roi_doc_lai() {
        assert_eq!(ghi_moc(3675.5), "01:01:15.500");
        assert_eq!(doc_moc(&ghi_moc(123.456)), Ok(Some(123.456)));
    }

    #[test]
    fn kiem_doan() {
        let mut d = Doan::new("a.mp4".into());
        assert_eq!(d.kiem().unwrap().1, None);
        d.tu = "1:00".into();
        d.den = "1:30".into();
        let c = d.kiem().unwrap();
        assert_eq!((c.1, c.2), (Some(60.0), Some(30.0)));
        d.den = "0:30".into();
        assert!(d.kiem().is_err());
        d.tu = "0".into();
        d.den = "10".into();
        assert_eq!(d.kiem().unwrap().1, None);
    }
}
