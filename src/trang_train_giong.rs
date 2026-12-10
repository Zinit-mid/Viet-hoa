//! Trang "Train giọng" (Lồng tiếng > Train giọng):
//! Gửi video/audio dài (10–30 phút, 1 người nói) → cắt clip + chép lời Whisper →
//! train LoRA trên VieNeu-TTS v3 Turbo → nghe thử & dùng thẳng trong Thuyết minh phim.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use crate::viet_hoa::train_giong as tg;
use crate::{giong_doc, kieu};

#[derive(Default)]
struct TrangThai {
    dang_chay: bool,
    viec: String,
    thong_bao: String,
    xong: usize,
    tong: usize,
    loi: Option<String>,
    id_vua_chuan_bi: Option<String>,
    wav_nghe_thu: Option<PathBuf>,
}

pub struct TrangTrainGiong {
    // Bước 1: nhập video/audio dài
    ten: String,
    mo_ta: String,
    gioi_tinh: String,
    nguon: Vec<PathBuf>,
    mo_hinh_whisper: String,
    gop_them: bool,
    // Bước 2: dataset & cấu hình train
    id_chon: String,
    clips: Vec<tg::ClipMau>,
    da_sua_clips: bool,
    epochs: u32,
    rank: u32,
    train_sau: bool,
    grad_checkpoint: bool,
    // Bước 3: danh sách & nghe thử
    ds: Vec<tg::GiongTrain>,
    cau_thu: String,
    // Tiến trình nền
    tt: Arc<Mutex<TrangThai>>,
    dung: Arc<AtomicBool>,
}

impl Default for TrangTrainGiong {
    fn default() -> Self {
        let ds = tg::liet_ke();
        let id_chon = ds.first().map(|g| g.id.clone()).unwrap_or_default();
        let clips = if id_chon.is_empty() {
            Vec::new()
        } else {
            tg::doc_clips(&id_chon)
        };
        Self {
            ten: String::new(),
            mo_ta: String::new(),
            gioi_tinh: "male".to_string(),
            nguon: Vec::new(),
            mo_hinh_whisper: "medium".to_string(),
            gop_them: true,
            id_chon,
            clips,
            da_sua_clips: false,
            epochs: 3,
            rank: 16,
            train_sau: false,
            grad_checkpoint: false,
            ds,
            cau_thu: "Xin chào, đây là giọng thuyết minh vừa được huấn luyện riêng cho bạn."
                .to_string(),
            tt: Arc::new(Mutex::new(TrangThai::default())),
            dung: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl TrangTrainGiong {
    pub fn dang_ky_tt(&self) {
        let tt = Arc::clone(&self.tt);
        crate::tien_trinh::dang_ky("train_giong", None, move || {
            let t = tt.lock().unwrap();
            let tien = if t.tong > 0 {
                Some((t.xong as f32 / t.tong as f32).clamp(0.0, 1.0))
            } else {
                None
            };
            crate::tien_trinh::Anh {
                dang_ban: t.dang_chay,
                ten: "Train giọng".into(),
                thong_bao: t.thong_bao.clone(),
                tien,
                loi: t.loi.is_some(),
            }
        });
    }

    fn nap_lai_ds(&mut self) {
        self.ds = tg::liet_ke();
        if !self.id_chon.is_empty() && !self.ds.iter().any(|g| g.id == self.id_chon) {
            self.id_chon.clear();
            self.clips.clear();
        }
        if self.id_chon.is_empty() {
            if let Some(g) = self.ds.first() {
                self.id_chon = g.id.clone();
                self.clips = tg::doc_clips(&self.id_chon);
            }
        }
    }

    fn chon_id(&mut self, id: String) {
        self.id_chon = id;
        self.clips = tg::doc_clips(&self.id_chon);
        self.da_sua_clips = false;
    }

    fn chay_chuan_bi(&mut self) {
        if self.ten.trim().is_empty() {
            self.tt.lock().unwrap().loi = Some("Hãy nhập tên giọng trước.".into());
            return;
        }
        if self.nguon.is_empty() {
            self.tt.lock().unwrap().loi = Some("Hãy chọn ít nhất 1 file video hoặc audio.".into());
            return;
        }
        let tuy = tg::TuyChuanBi {
            ten: self.ten.clone(),
            mo_ta: self.mo_ta.clone(),
            gioi_tinh: self.gioi_tinh.clone(),
            nguon: self.nguon.clone(),
            mo_hinh_whisper: self.mo_hinh_whisper.clone(),
            gop_them: self.gop_them,
        };
        self.dung.store(false, Ordering::SeqCst);
        {
            let mut t = self.tt.lock().unwrap();
            t.dang_chay = true;
            t.viec = "Chuẩn bị dữ liệu".into();
            t.thong_bao = "Đang tách âm thanh...".into();
            t.xong = 0;
            t.tong = 0;
            t.loi = None;
            t.id_vua_chuan_bi = None;
        }
        let tt = Arc::clone(&self.tt);
        let dung = Arc::clone(&self.dung);
        std::thread::spawn(move || {
            let tt_b = Arc::clone(&tt);
            let tt_t = Arc::clone(&tt);
            let kq = tg::chuan_bi_tu_video(
                &tuy,
                &dung,
                &|s| {
                    tt_b.lock().unwrap().thong_bao = s.to_string();
                },
                &|a, b| {
                    let mut x = tt_t.lock().unwrap();
                    x.xong = a;
                    x.tong = b;
                },
            );
            let mut t = tt.lock().unwrap();
            t.dang_chay = false;
            match kq {
                Ok(Some(g)) => {
                    t.thong_bao = format!(
                        "Đã cắt xong {} clip ({:.1} phút) cho giọng '{}'.",
                        g.so_clip,
                        g.tong_giay / 60.0,
                        g.ten
                    );
                    t.id_vua_chuan_bi = Some(g.id);
                }
                Ok(None) => t.thong_bao = "Đã dừng chuẩn bị dữ liệu.".into(),
                Err(e) => t.loi = Some(e.to_string()),
            }
        });
    }

    fn chay_train(&mut self) {
        if self.id_chon.is_empty() {
            return;
        }
        if self.da_sua_clips {
            if let Err(e) = tg::luu_clips(&self.id_chon, &self.clips) {
                self.tt.lock().unwrap().loi = Some(format!("Không lưu được danh sách clip: {e}"));
                return;
            }
            self.da_sua_clips = false;
        }
        let tuy = tg::TuyTrain {
            id: self.id_chon.clone(),
            epochs: self.epochs,
            rank: self.rank,
            train_sau: self.train_sau,
            grad_checkpoint: self.grad_checkpoint,
            lam_lai_parquet: false,
        };
        self.dung.store(false, Ordering::SeqCst);
        {
            let mut t = self.tt.lock().unwrap();
            t.dang_chay = true;
            t.viec = "Train LoRA".into();
            t.thong_bao = "Đang chuẩn bị môi trường train...".into();
            t.xong = 0;
            t.tong = 0;
            t.loi = None;
        }
        let tt = Arc::clone(&self.tt);
        let dung = Arc::clone(&self.dung);
        std::thread::spawn(move || {
            let _khoa = match crate::ai_local::KhoaLongTieng::vao() {
                Ok(k) => k,
                Err(e) => {
                    let mut t = tt.lock().unwrap();
                    t.dang_chay = false;
                    t.loi = Some(e.to_string());
                    return;
                }
            };
            let tt_b = Arc::clone(&tt);
            let tt_t = Arc::clone(&tt);
            let kq = tg::train_lora(
                &tuy,
                &dung,
                &|s| {
                    tt_b.lock().unwrap().thong_bao = s.to_string();
                },
                &|a, b| {
                    let mut x = tt_t.lock().unwrap();
                    x.xong = a;
                    x.tong = b;
                },
            );
            let mut t = tt.lock().unwrap();
            t.dang_chay = false;
            match kq {
                Ok(true) => {
                    t.thong_bao =
                        "Train giọng xong! Bạn có thể bấm Nghe thử hoặc chọn ngay trong Thuyết minh phim."
                            .into();
                    t.id_vua_chuan_bi = Some(tuy.id);
                }
                Ok(false) => t.thong_bao = "Đã dừng train.".into(),
                Err(e) => t.loi = Some(e.to_string()),
            }
        });
    }

    fn chay_doc_thu(&mut self, id: String) {
        let cau = self.cau_thu.trim().to_string();
        if cau.is_empty() {
            return;
        }
        self.dung.store(false, Ordering::SeqCst);
        {
            let mut t = self.tt.lock().unwrap();
            t.dang_chay = true;
            t.viec = "Đọc thử".into();
            t.thong_bao = "Đang đọc thử bằng giọng đã train...".into();
            t.xong = 0;
            t.tong = 0;
            t.loi = None;
            t.wav_nghe_thu = None;
        }
        let tt = Arc::clone(&self.tt);
        let dung = Arc::clone(&self.dung);
        std::thread::spawn(move || {
            let _khoa = match crate::ai_local::KhoaLongTieng::vao() {
                Ok(k) => k,
                Err(e) => {
                    let mut t = tt.lock().unwrap();
                    t.dang_chay = false;
                    t.loi = Some(e.to_string());
                    return;
                }
            };
            let tt_b = Arc::clone(&tt);
            let kq = tg::doc_thu(&id, &cau, &dung, &|s| {
                tt_b.lock().unwrap().thong_bao = s.to_string();
            });
            let mut t = tt.lock().unwrap();
            t.dang_chay = false;
            match kq {
                Ok(p) => {
                    t.thong_bao = "Đọc thử xong.".into();
                    t.wav_nghe_thu = Some(p);
                }
                Err(e) => t.loi = Some(e.to_string()),
            }
        });
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        // Nhận kết quả từ luồng nền
        let (dang_chay, thong_bao, xong, tong, loi, id_moi, wav_thu) = {
            let mut t = self.tt.lock().unwrap();
            (
                t.dang_chay,
                t.thong_bao.clone(),
                t.xong,
                t.tong,
                t.loi.clone(),
                t.id_vua_chuan_bi.take(),
                t.wav_nghe_thu.take(),
            )
        };
        if let Some(id) = id_moi {
            self.nap_lai_ds();
            self.chon_id(id);
        }
        if let Some(p) = wav_thu {
            giong_doc::phat_wav(&p);
        }
        if dang_chay {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }

        ui.heading("Train giọng thuyết minh (LoRA)");
        ui.label(
            RichText::new(
                "Huấn luyện riêng 1 giọng trên VieNeu-TTS v3 Turbo để bám giọng & phong cách đọc hơn clone nhanh. \
                 Khuyên dùng 10–30 phút video/audio sạch (1 người nói duy nhất, ít nhạc nền), cần GPU NVIDIA.",
            )
            .small()
            .color(kieu::CHU_MO),
        );
        ui.add_space(6.0);

        // Thanh trạng thái khi đang chạy / lỗi
        if dang_chay || !thong_bao.is_empty() || loi.is_some() {
            kieu::khoi(ui, "Tiến trình", |ui| {
                if dang_chay {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(&thong_bao);
                        if ui.button("Dừng").clicked() {
                            self.dung.store(true, Ordering::SeqCst);
                        }
                    });
                    if tong > 0 {
                        let pt = (xong as f32 / tong as f32).clamp(0.0, 1.0);
                        ui.add(egui::ProgressBar::new(pt).text(format!("{xong}/{tong}")));
                    }
                } else if !thong_bao.is_empty() {
                    ui.label(RichText::new(&thong_bao).color(kieu::XANH));
                }
                if let Some(l) = &loi {
                    ui.label(RichText::new(l).color(Color32::from_rgb(230, 90, 90)));
                }
            });
            ui.add_space(6.0);
        }

        // BƯỚC 1: Gửi video dài để cắt dataset
        kieu::khoi(
            ui,
            "Bước 1 • Tạo dữ liệu từ video / audio dài",
            |ui| {
                ui.add_enabled_ui(!dang_chay, |ui| {
                    if !self.ds.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Đích dữ liệu:");
                            let dang_trung = self
                                .ds
                                .iter()
                                .find(|g| g.ten == self.ten || g.id == tg::slug_tu_ten(&self.ten));
                            let nhan_hien = match dang_trung {
                                Some(g) => format!(
                                    "Gộp vào: {} ({} clip · {:.1} phút)",
                                    g.ten,
                                    g.so_clip,
                                    g.tong_giay / 60.0
                                ),
                                None => "+ Tạo giọng mới".into(),
                            };
                            let mut chon_cu: Option<tg::GiongTrain> = None;
                            let mut tao_moi = false;
                            egui::ComboBox::from_id_salt("tg_chon_b1")
                                .selected_text(nhan_hien)
                                .width(340.0)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(dang_trung.is_none(), "+ Tạo giọng mới")
                                        .clicked()
                                    {
                                        tao_moi = true;
                                    }
                                    ui.separator();
                                    for g in &self.ds {
                                        let chon = dang_trung.is_some_and(|x| x.id == g.id);
                                        let nhan = format!(
                                            "{} ({} clip · {:.1} phút)",
                                            g.ten,
                                            g.so_clip,
                                            g.tong_giay / 60.0
                                        );
                                        if ui.selectable_label(chon, nhan).clicked() {
                                            chon_cu = Some(g.clone());
                                        }
                                    }
                                });
                            if tao_moi {
                                self.ten.clear();
                                self.mo_ta.clear();
                                self.gop_them = false;
                            } else if let Some(g) = chon_cu {
                                self.ten = g.ten;
                                self.mo_ta = g.mo_ta;
                                self.gioi_tinh = g.gioi_tinh;
                                self.gop_them = true;
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("Tên giọng:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ten)
                                .desired_width(220.0)
                                .hint_text("VD: Thuyết minh Nam trầm"),
                        );
                        ui.label("Giới tính:");
                        egui::ComboBox::from_id_salt("tg_gt")
                            .selected_text(match self.gioi_tinh.as_str() {
                                "male" => "Nam",
                                "female" => "Nữ",
                                _ => "Không rõ",
                            })
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.gioi_tinh, "male".into(), "Nam");
                                ui.selectable_value(&mut self.gioi_tinh, "female".into(), "Nữ");
                                ui.selectable_value(&mut self.gioi_tinh, String::new(), "Không rõ");
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Mô tả:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.mo_ta)
                                .desired_width(340.0)
                                .hint_text("VD: Nam · Bắc · Giọng thuyết minh phim"),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Chọn video / audio dài...").clicked() {
                            if let Some(fs) = rfd::FileDialog::new()
                                .add_filter(
                                    "Video / Audio",
                                    &[
                                        "mp4", "mkv", "mov", "avi", "webm", "mp3", "wav", "m4a",
                                        "flac",
                                    ],
                                )
                                .pick_files()
                            {
                                for f in fs {
                                    if !self.nguon.contains(&f) {
                                        self.nguon.push(f);
                                    }
                                }
                            }
                        }
                        if !self.nguon.is_empty() && ui.small_button("Xóa danh sách").clicked() {
                            self.nguon.clear();
                        }
                        ui.label("Whisper:");
                        egui::ComboBox::from_id_salt("tg_wh")
                            .selected_text(&self.mo_hinh_whisper)
                            .width(100.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.mo_hinh_whisper,
                                    "small".into(),
                                    "small (nhanh)",
                                );
                                ui.selectable_value(
                                    &mut self.mo_hinh_whisper,
                                    "medium".into(),
                                    "medium (cân bằng)",
                                );
                                ui.selectable_value(
                                    &mut self.mo_hinh_whisper,
                                    "large-v3".into(),
                                    "large-v3 (chính xác nhất)",
                                );
                            });
                    });
                    if !self.nguon.is_empty() {
                        let mut xoa = None;
                        for (i, p) in self.nguon.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(
                                        p.file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_default(),
                                    )
                                    .small(),
                                )
                                .on_hover_text(p.display().to_string());
                                if ui.small_button("✕").clicked() {
                                    xoa = Some(i);
                                }
                            });
                        }
                        if let Some(i) = xoa {
                            self.nguon.remove(i);
                        }
                    }
                    ui.checkbox(
                        &mut self.gop_them,
                        "Gộp thêm vào bộ dữ liệu cùng tên (giữ clip cũ, nối thêm tập mới)",
                    );
                    ui.add_space(4.0);
                    if ui
                        .button("1. Chuẩn bị dữ liệu (tách tiếng & cắt clip)")
                        .clicked()
                    {
                        self.chay_chuan_bi();
                    }
                });
            },
        );

        ui.add_space(6.0);

        // BƯỚC 2: Xem clip & Train LoRA
        kieu::khoi(
            ui,
            "Bước 2 • Kiểm tra dữ liệu & Train LoRA",
            |ui| {
                ui.add_enabled_ui(!dang_chay, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Bộ dữ liệu:");
                    let ten_chon = self
                        .ds
                        .iter()
                        .find(|g| g.id == self.id_chon)
                        .map(|g| format!("{} ({} clip · {:.1} phút)", g.ten, g.so_clip, g.tong_giay / 60.0))
                        .unwrap_or_else(|| "(chưa có)".into());
                    let mut chon_moi = None;
                    egui::ComboBox::from_id_salt("tg_ds")
                        .selected_text(ten_chon)
                        .width(320.0)
                        .show_ui(ui, |ui| {
                            for g in &self.ds {
                                let nhan = format!(
                                    "{} ({} clip · {:.1} phút){}",
                                    g.ten,
                                    g.so_clip,
                                    g.tong_giay / 60.0,
                                    if g.da_train { " ✓" } else { "" }
                                );
                                if ui.selectable_label(self.id_chon == g.id, nhan).clicked() {
                                    chon_moi = Some(g.id.clone());
                                }
                            }
                        });
                    if let Some(id) = chon_moi {
                        self.chon_id(id);
                    }
                    if ui.small_button("Làm mới").clicked() {
                        self.nap_lai_ds();
                    }
                });

                if !self.id_chon.is_empty() {
                    let tong_phut: f32 = self.clips.iter().map(|c| c.giay).sum::<f32>() / 60.0;
                    let mau = if tong_phut < 5.0 {
                        kieu::CAM
                    } else {
                        kieu::XANH
                    };
                    ui.label(
                        RichText::new(format!(
                            "Hiện có {} clip • tổng {:.1} phút (đẹp nhất: 10–30 phút, 100–300 câu).",
                            self.clips.len(),
                            tong_phut
                        ))
                        .small()
                        .color(mau),
                    );

                    ui.horizontal_wrapped(|ui| {
                        ui.label("Epochs:");
                        ui.add(egui::DragValue::new(&mut self.epochs).range(1..=10));
                        ui.label("LoRA rank:");
                        egui::ComboBox::from_id_salt("tg_rank")
                            .selected_text(self.rank.to_string())
                            .width(70.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.rank, 16, "16 (mặc định)");
                                ui.selectable_value(&mut self.rank, 32, "32 (data nhiều)");
                            });
                        ui.checkbox(&mut self.train_sau, "Train sâu chất giọng (--target all)")
                            .on_hover_text(
                                "Train thêm bộ giải mã âm học để bám chất giọng thật hơn (khuyên bật khi có từ 25 phút audio sạch trở lên)",
                            );
                        ui.checkbox(&mut self.grad_checkpoint, "Tiết kiệm VRAM");
                    });

                    ui.horizontal(|ui| {
                        if ui.button("2. Bắt đầu Train giọng").clicked() {
                            self.chay_train();
                        }
                        if self.da_sua_clips && ui.button("Lưu sửa clip").clicked() {
                            if let Err(e) = tg::luu_clips(&self.id_chon, &self.clips) {
                                self.tt.lock().unwrap().loi = Some(e.to_string());
                            } else {
                                self.da_sua_clips = false;
                                self.nap_lai_ds();
                            }
                        }
                    });

                    // Danh sách clip để nghe thử / xóa clip nhiễu / sửa lời
                    egui::CollapsingHeader::new(format!(
                        "Xem / sửa {} clip đã cắt",
                        self.clips.len()
                    ))
                    .default_open(false)
                    .show(ui, |ui| {
                        let raw_dir = tg::thu_muc_giong(&self.id_chon)
                            .join("dataset")
                            .join("raw_audio");
                        let mut xoa = None;
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for (i, c) in self.clips.iter_mut().enumerate().take(400) {
                                    ui.horizontal(|ui| {
                                        if ui.small_button("▶").on_hover_text("Nghe clip").clicked() {
                                            giong_doc::phat_wav(&raw_dir.join(&c.file));
                                        }
                                        ui.label(RichText::new(format!("{:.1}s", c.giay)).small().weak());
                                        if ui
                                            .add(egui::TextEdit::singleline(&mut c.chu).desired_width(420.0))
                                            .changed()
                                        {
                                            self.da_sua_clips = true;
                                        }
                                        if ui.small_button("✕").on_hover_text("Xóa clip này").clicked() {
                                            xoa = Some(i);
                                        }
                                    });
                                }
                            });
                        if let Some(i) = xoa {
                            self.clips.remove(i);
                            self.da_sua_clips = true;
                        }
                    });
                }
            });
            },
        );

        ui.add_space(6.0);

        // BƯỚC 3: Danh sách giọng đã train & nghe thử
        kieu::khoi(
            ui,
            "Bước 3 • Giọng đã train (dùng ngay trong Thuyết minh phim)",
            |ui| {
                let da_train: Vec<tg::GiongTrain> =
                    self.ds.iter().filter(|g| g.da_train).cloned().collect();
                if da_train.is_empty() {
                    ui.label(
                        RichText::new(
                            "Chưa có giọng nào train xong. Hoàn tất Bước 1 và Bước 2 ở trên.",
                        )
                        .color(kieu::CHU_MO),
                    );
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label("Câu nghe thử:");
                    ui.add(egui::TextEdit::singleline(&mut self.cau_thu).desired_width(420.0));
                });
                ui.add_space(4.0);
                let mut xoa_id = None;
                let mut thu_id = None;
                let mut kho_id: Option<(String, String)> = None;
                let kho_dir = crate::viet_hoa::clone_giong::kho_giong();
                for g in &da_train {
                    let da_co_kho = kho_dir.join(format!("{}.wav", g.id)).is_file();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&g.ten).strong());
                        ui.label(
                            RichText::new(format!(
                                "({} clip · {:.1} phút)",
                                g.so_clip,
                                g.tong_giay / 60.0
                            ))
                            .small()
                            .weak(),
                        );
                        ui.add_enabled_ui(!dang_chay, |ui| {
                            if ui.small_button("▶ Nghe thử").clicked() {
                                thu_id = Some(g.id.clone());
                            }
                            let nhan_kho = if da_co_kho {
                                "✓ Đã trong kho (cập nhật)"
                            } else {
                                "+ Đưa vào kho giọng"
                            };
                            if ui
                                .small_button(nhan_kho)
                                .on_hover_text(
                                    "Lưu mẫu 48 kHz vào Kho giọng để dùng cho Lồng tiếng game, Clone giọng và Thuyết minh",
                                )
                                .clicked()
                            {
                                kho_id = Some((g.id.clone(), g.ten.clone()));
                            }
                            if ui.small_button("Mở thư mục").clicked() {
                                crate::duong_dan::mo_explorer(&tg::thu_muc_merged(&g.id));
                            }
                            if ui.small_button("Xóa").clicked() {
                                xoa_id = Some(g.id.clone());
                            }
                        });
                    });
                }
                if let Some(l) = &loi {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(l)
                            .small()
                            .color(Color32::from_rgb(230, 90, 90)),
                    );
                }
                if let Some(id) = thu_id {
                    self.chay_doc_thu(id);
                }
                if let Some((id, ten)) = kho_id {
                    let mut t = self.tt.lock().unwrap();
                    match tg::dua_vao_kho(&id) {
                        Ok(p) => {
                            t.loi = None;
                            t.thong_bao = format!(
                                "Đã đưa '{}' vào kho giọng ({}).",
                                ten,
                                p.file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            );
                        }
                        Err(e) => t.loi = Some(e.to_string()),
                    }
                }
                if let Some(id) = xoa_id {
                    let _ = tg::xoa_giong(&id);
                    self.nap_lai_ds();
                }
            },
        );
    }
}
