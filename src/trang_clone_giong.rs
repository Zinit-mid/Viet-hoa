//! Trang Clone giọng: file ghi âm → giọng mẫu → nghe thử → lưu kho → gán cho người nói từng game.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use crate::giong_doc;
use crate::viet_hoa::clone_giong as cg;

#[derive(Default)]
struct Chung {
    thong_bao: String,
    dang_ban: bool,
    /// giọng mẫu đã xử lý (mono 48 kHz)
    mau: Option<Vec<f32>>,
    /// mô tả giọng mẫu: tên file + đoạn giây
    mau_mo_ta: String,
    /// file chờ phát – luồng giao diện phát để âm thanh không bị ngắt khi luồng nền kết thúc
    cho_phat: Option<PathBuf>,
    /// 2 bản đọc thử gần nhất để so sánh: (số bản, mô tả, file)
    ban_thu: Vec<(u32, String, PathBuf)>,
    so_ban: u32,
}

/// Giữ riêng kết quả đọc thử (thư mục đọc thử bị xóa ở lần chạy sau), chỉ nhớ 2 bản gần nhất.
fn luu_ban_thu(c: &mut Chung, ra: &std::path::Path, mo_ta: String) -> std::io::Result<PathBuf> {
    let thu_muc = crate::duong_dan::du_lieu()
        .join("tam")
        .join("clone_so_sanh");
    std::fs::create_dir_all(&thu_muc)?;
    c.so_ban += 1;
    let p = thu_muc.join(format!("ban_{}.wav", c.so_ban));
    std::fs::copy(ra, &p)?;
    c.ban_thu.push((c.so_ban, mo_ta, p.clone()));
    if c.ban_thu.len() > 2 {
        let (_, _, cu) = c.ban_thu.remove(0);
        let _ = std::fs::remove_file(cu);
    }
    Ok(p)
}

pub struct TrangCloneGiong {
    nguon: String,
    bat_dau: f64,
    ket_thuc: f64,
    cau_thu: String,
    khu_on: bool,
    ten_luu: String,
    ghi_de: bool,
    phan: usize,
    ds_muc: Vec<cg::MucGan>,
    dang_tai_muc: Arc<Mutex<Option<Vec<cg::MucGan>>>>,
    da_tai_muc: bool,
    nguoi: String,
    chon: Option<String>,
    kho: Vec<String>,
    bang_giong: crate::chon_giong::BangChonGiong,
    c: Arc<Mutex<Chung>>,
    dung: Arc<AtomicBool>,
}

fn muc_mac_dinh() -> Vec<cg::MucGan> {
    vec![
        cg::MucGan {
            ten: "Crimson Desert – nhân vật có tên (A)".into(),
            dich: cg::DichGan::PhanBo("A".into()),
        },
        cg::MucGan {
            ten: "Crimson Desert – dân thường (B)".into(),
            dich: cg::DichGan::PhanBo("B".into()),
        },
        cg::MucGan {
            ten: "Tomb Raider (2013)".into(),
            dich: cg::DichGan::PhanBo("TR2013".into()),
        },
    ]
}

impl Default for TrangCloneGiong {
    fn default() -> Self {
        Self {
            nguon: String::new(),
            bat_dau: 0.0,
            ket_thuc: 0.0,
            cau_thu:
                "Xin chào, tôi là một nhân vật trong game. Hãy cẩn thận, phía trước có kẻ thù."
                    .into(),
            khu_on: true,
            ten_luu: String::new(),
            ghi_de: false,
            phan: 0,
            ds_muc: muc_mac_dinh(),
            dang_tai_muc: Arc::new(Mutex::new(None)),
            da_tai_muc: false,
            nguoi: String::new(),
            chon: None,
            kho: cg::liet_ke(),
            bang_giong: Default::default(),
            c: Arc::new(Mutex::new(Chung::default())),
            dung: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn the(ui: &mut egui::Ui, tieu_de: &str, noi: impl FnOnce(&mut egui::Ui)) {
    crate::kieu::khoi(ui, tieu_de, noi);
}

impl TrangCloneGiong {
    /// Đăng ký tiến trình toàn cục (thanh ở đáy cửa sổ).
    pub fn dang_ky_tt(&self) {
        let c = self.c.clone();
        crate::tien_trinh::dang_ky(
            "clone_giong",
            crate::tien_trinh::co_dinh(self.dung.clone()),
            move || {
                let g = c.lock().unwrap();
                crate::tien_trinh::Anh {
                    dang_ban: g.dang_ban,
                    ten: "Clone giọng".into(),
                    thong_bao: g.thong_bao.clone(),
                    tien: None,
                    loi: g.thong_bao.starts_with("Lỗi"),
                }
            },
        );
    }

    fn nen(&self, viec: impl FnOnce(&Arc<Mutex<Chung>>, &Arc<AtomicBool>) + Send + 'static) {
        {
            let mut c = self.c.lock().unwrap();
            if c.dang_ban {
                return;
            }
            c.dang_ban = true;
        }
        self.dung.store(false, Ordering::SeqCst);
        let (c, d) = (self.c.clone(), self.dung.clone());
        std::thread::spawn(move || {
            viec(&c, &d);
            c.lock().unwrap().dang_ban = false;
        });
    }

    fn tu_chon_mau(&self, nguon: PathBuf) {
        self.nen(move |c, dung| {
            {
                let mut g = c.lock().unwrap();
                g.thong_bao = "Đang quét âm thanh để tìm đoạn giọng rõ nhất...".into();
                g.mau = None;
                g.mau_mo_ta.clear();
            }
            let kq = (|| -> anyhow::Result<_> {
                let tam = tempfile::tempdir()?;
                let mau = cg::mau_tu_dong::chuan_bi(&nguon, &tam.path().join("mau.wav"), dung)?;
                let am = cg::mau_tu_dong::doc_mau(&mau)?;
                Ok((mau.start_sec, mau.duration_sec, am))
            })();
            let mut g = c.lock().unwrap();
            if dung.load(Ordering::SeqCst) {
                g.thong_bao = "Đã hủy chọn mẫu tự động.".into();
                return;
            }
            match kq {
                Ok((a, dai, am)) => {
                    let b = a + dai;
                    let ten = nguon
                        .file_name()
                        .unwrap_or(nguon.as_os_str())
                        .to_string_lossy();
                    g.mau_mo_ta = format!("{ten}, giây {a:.2}–{b:.2} ({dai:.2} giây)");
                    g.thong_bao = "Đã tự chọn mẫu. Bấm Nghe mẫu đã xử lý để kiểm tra.".into();
                    g.mau = Some(am);
                }
                Err(e) => g.thong_bao = format!("Lỗi: {e}"),
            }
        });
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        ui.heading("Clone giọng");
        ui.label("Chọn tệp ghi âm hoặc video. Bạn có thể tự chọn đoạn giọng rõ nhất hoặc cắt theo mốc, sau đó nghe thử và lưu vào kho giọng.");
        ui.add_space(8.0);
        let cho_phat = self.c.lock().unwrap().cho_phat.take();
        if let Some(p) = cho_phat {
            giong_doc::phat_wav(&p);
        }
        let (ban, tb, co_mau, mau_tk, mau_mo_ta) = {
            let c = self.c.lock().unwrap();
            (
                c.dang_ban,
                c.thong_bao.clone(),
                c.mau.is_some(),
                c.mau.as_ref().map(|m| cg::thong_ke(m)),
                c.mau_mo_ta.clone(),
            )
        };
        if ban {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }

        the(ui, "1. FILE GHI ÂM", |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.nguon)
                        .desired_width(520.0)
                        .hint_text("đường dẫn file wav / mp3 / m4a / mp4..."),
                );
                if ui.button("Chọn file...").clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter(
                            "Âm thanh / video",
                            &[
                                "wav", "mp3", "m4a", "ogg", "flac", "aac", "wma", "mp4", "mkv",
                                "webm",
                            ],
                        )
                        .pick_file()
                    {
                        self.nguon = p.to_string_lossy().into_owned();
                    }
                }
            });
            let nguon = self.nguon.trim().trim_matches('"');
            if crate::kieu::nut_tien_do(
                ui,
                "clone_giong",
                "Tự chọn mẫu 8 giây",
                "Đang tìm mẫu",
                crate::kieu::CAM,
                !ban && !nguon.is_empty(),
            ) {
                self.tu_chon_mau(PathBuf::from(nguon));
            }
            ui.horizontal(|ui| {
                ui.label("Từ giây");
                ui.add(
                    egui::DragValue::new(&mut self.bat_dau)
                        .range(0.0..=36000.0)
                        .speed(0.1)
                        .fixed_decimals(1),
                );
                ui.label("đến giây");
                ui.add(
                    egui::DragValue::new(&mut self.ket_thuc)
                        .range(0.0..=36000.0)
                        .speed(0.1)
                        .fixed_decimals(1),
                );
                ui.label(
                    RichText::new("(tối đa 8 giây; đến = 0: lấy 8 giây từ giây bắt đầu)")
                        .small()
                        .weak(),
                );
            });
            if ui
                .add_enabled(
                    !ban && !self.nguon.trim().is_empty(),
                    egui::Button::new("▶ Nghe đoạn đã chọn (chưa xử lý)"),
                )
                .clicked()
            {
                let (p, a, b) = (
                    PathBuf::from(self.nguon.trim().trim_matches('"')),
                    self.bat_dau,
                    self.ket_thuc,
                );
                giong_doc::dung_wav();
                self.nen(move |c, _| {
                    c.lock().unwrap().thong_bao = "Đang đọc file...".into();
                    let kq = cg::cat_doan_goc(&p, a, b).and_then(|(x, sr, a, b)| {
                        let ra = crate::duong_dan::du_lieu()
                            .join("tam")
                            .join("clone_doan_goc.wav");
                        std::fs::create_dir_all(ra.parent().unwrap())?;
                        crate::viet_hoa::wwise::ghi_wav16(&ra, &x, sr)?;
                        Ok((ra, a, b))
                    });
                    let mut g = c.lock().unwrap();
                    match kq {
                        Ok((ra, a, b)) => {
                            g.thong_bao = format!("Đang phát đoạn gốc từ giây {a:.1} đến {b:.1}.");
                            g.cho_phat = Some(ra);
                        }
                        Err(e) => g.thong_bao = format!("Lỗi: {e}"),
                    }
                });
            }
            if crate::kieu::nut_tien_do(
                ui,
                "clone_giong",
                "Xử lý giọng mẫu",
                "Đang xử lý",
                crate::kieu::CAM,
                !ban && !self.nguon.trim().is_empty(),
            ) {
                let (p, a, b) = (
                    PathBuf::from(self.nguon.trim().trim_matches('"')),
                    self.bat_dau,
                    self.ket_thuc,
                );
                self.nen(move |c, _| {
                    c.lock().unwrap().thong_bao = "Đang đọc và xử lý file...".into();
                    let ten = p
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let kq = cg::chuan_bi_doan(&p, a, b);
                    let mut g = c.lock().unwrap();
                    match kq {
                        Ok((m, a, b)) => {
                            g.mau_mo_ta = format!("{ten}, giây {a:.1}–{b:.1}");
                            let (s, r) = cg::thong_ke(&m);
                            g.thong_bao = format!("Đã tạo giọng mẫu {s:.1} giây (độ to {r:.3}). Bấm Nghe mẫu để kiểm tra.");
                            g.mau = Some(m);
                        }
                        Err(e) => {
                            g.thong_bao = format!("Lỗi: {e}");
                            g.mau = None;
                        }
                    }
                });
            }
        });

        the(ui, "2. NGHE THỬ", |ui| {
            if co_mau {
                ui.label(RichText::new(mau_mo_ta).small());
            }
            if let Some((s, _)) = mau_tk {
                if s < 5.0 {
                    ui.label(
                        RichText::new(format!("Giọng mẫu dài {s:.1} giây – tốt nhất 6–8 giây."))
                            .color(Color32::YELLOW),
                    );
                }
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(co_mau, egui::Button::new("▶ Nghe mẫu đã xử lý"))
                    .clicked()
                {
                    let m = self.c.lock().unwrap().mau.clone();
                    if let Some(m) = m {
                        giong_doc::dung_wav();
                        let p = crate::duong_dan::du_lieu()
                            .join("tam")
                            .join("clone_nghe_mau.wav");
                        let _ = std::fs::create_dir_all(p.parent().unwrap());
                        if crate::viet_hoa::wwise::ghi_wav16(&p, &m, cg::TAN_SO).is_ok() {
                            giong_doc::phat_wav(&p);
                        }
                    }
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut self.cau_thu)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            crate::kieu::cong_tac(ui, &mut self.khu_on, "khử ồn giọng mẫu");
            ui.label(
                RichText::new(
                    "Công tắc này chỉ áp dụng cho đọc thử ở đây, lồng tiếng game vẫn như cũ.",
                )
                .small()
                .weak(),
            );
            if ui
                .add_enabled(
                    !ban && co_mau && crate::viet_hoa::giong_vieneu::tim_vieneu().is_some(),
                    egui::Button::new("▶ VieNeu đọc câu này bằng giọng mẫu"),
                )
                .clicked()
            {
                let (m, mo_ta) = {
                    let c = self.c.lock().unwrap();
                    (c.mau.clone().unwrap_or_default(), c.mau_mo_ta.clone())
                };
                let (chu, khu_on) = (self.cau_thu.clone(), self.khu_on);
                let mo_ta = format!(
                    "{} khử ồn · {mo_ta} · \"{}\"",
                    if khu_on { "CÓ" } else { "KHÔNG" },
                    chu.trim().chars().take(40).collect::<String>()
                );
                self.nen(move |c, d| {
                    c.lock().unwrap().thong_bao =
                        "VieNeu đang nạp mô hình và đọc (~15–30 giây)...".into();
                    let kq = cg::nghe_thu(&m, &chu, khu_on, d, &|s| {
                        c.lock().unwrap().thong_bao = s.to_string()
                    });
                    let mut g = c.lock().unwrap();
                    match kq {
                        Ok(Some(p)) => match luu_ban_thu(&mut g, &p, mo_ta) {
                            Ok(giu) => {
                                g.thong_bao = "Đang phát giọng đọc thử.".into();
                                g.cho_phat = Some(giu);
                            }
                            Err(e) => g.thong_bao = format!("Lỗi: không lưu được bản đọc thử: {e}"),
                        },
                        Ok(None) => g.thong_bao = "Đã dừng.".into(),
                        Err(e) => g.thong_bao = format!("Lỗi: {e}"),
                    }
                });
            }
            let ban_thu = self.c.lock().unwrap().ban_thu.clone();
            if !ban_thu.is_empty() {
                ui.label("So sánh 2 bản gần nhất (đổi công tắc hoặc đoạn giây rồi đọc lại):");
                for (so, mo_ta, p) in ban_thu {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(format!("▶ Bản {so}")).clicked() {
                            giong_doc::phat_wav(&p);
                        }
                        ui.label(RichText::new(mo_ta).small());
                    });
                }
            }
            if crate::viet_hoa::giong_vieneu::tim_vieneu().is_none() {
                ui.label(
                    RichText::new("Cần VieNeu (bản GPU) để đọc câu thử bằng giọng mẫu.")
                        .color(Color32::YELLOW),
                );
            }
        });

        the(ui, "3. LƯU VÀO KHO GIỌNG", |ui| {
            ui.horizontal(|ui| {
                ui.label("Tên giọng:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.ten_luu)
                        .desired_width(220.0)
                        .hint_text("vd nam_tre_2"),
                );
                crate::kieu::cong_tac(ui, &mut self.ghi_de, "ghi đè nếu trùng tên");
                if ui
                    .add_enabled(
                        co_mau && !self.ten_luu.trim().is_empty(),
                        egui::Button::new("Lưu"),
                    )
                    .clicked()
                {
                    let m = self.c.lock().unwrap().mau.clone().unwrap_or_default();
                    let tb = match cg::luu(&self.ten_luu, &m, self.ghi_de) {
                        Ok(p) => format!("Đã lưu {}", p.display()),
                        Err(e) => format!("Lỗi: {e}"),
                    };
                    self.c.lock().unwrap().thong_bao = tb;
                    self.kho = cg::liet_ke();
                }
            });
            ui.label(
                RichText::new(format!("Kho: {}", cg::kho_giong().display()))
                    .small()
                    .weak(),
            );
        });

        if let Some(ds) = self.dang_tai_muc.lock().unwrap().take() {
            let cu_dich = self.ds_muc.get(self.phan).map(|m| m.dich.clone());
            self.ds_muc = ds;
            self.phan = cu_dich
                .and_then(|d| self.ds_muc.iter().position(|m| m.dich == d))
                .unwrap_or(0);
        }
        if !self.da_tai_muc {
            self.da_tai_muc = true;
            let o = self.dang_tai_muc.clone();
            std::thread::spawn(move || {
                *o.lock().unwrap() = Some(cg::danh_sach_muc_gan());
            });
        }
        if self.phan >= self.ds_muc.len() {
            self.phan = 0;
        }
        let muc_hien_tai = self.ds_muc[self.phan].clone();

        the(ui, "4. GÁN GIỌNG CHO NHÂN VẬT", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Game / phần:");
                egui::ComboBox::from_id_salt("clone_phan")
                    .selected_text(&muc_hien_tai.ten)
                    .width(340.0)
                    .show_ui(ui, |ui| {
                        for (i, m) in self.ds_muc.iter().enumerate() {
                            ui.selectable_value(&mut self.phan, i, &m.ten);
                        }
                    });
                if ui
                    .button("Làm mới game")
                    .on_hover_text("Quét lại các game đã xuất giọng hoặc đã Việt hóa")
                    .clicked()
                {
                    let o = self.dang_tai_muc.clone();
                    std::thread::spawn(move || {
                        *o.lock().unwrap() = Some(cg::danh_sach_muc_gan());
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Người nói:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.nguoi)
                        .desired_width(220.0)
                        .hint_text("vd unique_kliff"),
                );
                let ds_nguoi = cg::nguoi_da_co_muc(&muc_hien_tai.dich);
                egui::ComboBox::from_id_salt("clone_nguoi")
                    .selected_text(format!("chọn có sẵn ({})", ds_nguoi.len()))
                    .show_ui(ui, |ui| {
                        for n in ds_nguoi {
                            if ui.selectable_label(self.nguoi == n, &n).clicked() {
                                self.nguoi = n;
                            }
                        }
                    });
            });
            let giong_dang_gan = (!self.nguoi.trim().is_empty())
                .then(|| cg::doc_gan_muc(&muc_hien_tai.dich).get(self.nguoi.trim()).cloned())
                .flatten();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(RichText::new(format!("Chọn & gán giọng từ kho ({} giọng)...", self.kho.len())).strong())
                    .clicked()
                {
                    self.kho = cg::liet_ke();
                    let tieu_de = if self.nguoi.trim().is_empty() {
                        format!("Chọn giọng trong kho – {}", muc_hien_tai.ten)
                    } else {
                        format!("Gán giọng cho {} – {}", self.nguoi.trim(), muc_hien_tai.ten)
                    };
                    let mac_dinh = self.chon.clone().or_else(|| giong_dang_gan.clone());
                    self.bang_giong.mo_bang(tieu_de, mac_dinh, false);
                }
                if let Some(f) = &self.chon {
                    if ui.small_button("▶").on_hover_text("Nghe giọng đang chọn").clicked() {
                        giong_doc::phat_wav(&cg::kho_giong().join(f));
                    }
                    ui.label(RichText::new(format!("Đang chọn: {f}")).strong());
                    if ui
                        .add_enabled(
                            !self.nguoi.trim().is_empty(),
                            egui::Button::new("Gán giọng đã chọn"),
                        )
                        .clicked()
                    {
                        let tb = match cg::gan_muc(&muc_hien_tai.dich, &self.nguoi, f) {
                            Ok(()) => format!(
                                "Đã gán {f} cho {} ({}) – lần lồng tiếng sau sẽ dùng giọng này.",
                                self.nguoi.trim(),
                                muc_hien_tai.ten
                            ),
                            Err(e) => format!("Lỗi: {e}"),
                        };
                        self.c.lock().unwrap().thong_bao = tb;
                    }
                }
                if let Some(cu) = &giong_dang_gan {
                    ui.label(RichText::new(format!("(Hiện đang gán: {cu})")).small().weak());
                }
                if ui.button("Làm mới kho").clicked() {
                    self.kho = cg::liet_ke();
                }
            });
            ui.label(RichText::new("Gán xong, chạy lại Lồng tiếng của game: giọng mới thay giọng cũ của người đó (câu đã lồng bằng giọng cũ được làm lại). Bản cũ của phan_bo.json được sao lưu 1 lần (.truoc_gan_tay).").small().weak());
        });

        match self.bang_giong.ve(ui.ctx(), &self.kho) {
            crate::chon_giong::KetQuaChon::Chon(f) => {
                self.chon = Some(f.clone());
                let tb = if self.nguoi.trim().is_empty() {
                    format!("Đã chọn giọng {f}. Nhập hoặc chọn Người nói rồi bấm Gán giọng đã chọn.")
                } else {
                    match cg::gan_muc(&muc_hien_tai.dich, &self.nguoi, &f) {
                        Ok(()) => format!(
                            "Đã gán {f} cho {} ({}) – lần lồng tiếng sau sẽ dùng giọng này.",
                            self.nguoi.trim(),
                            muc_hien_tai.ten
                        ),
                        Err(e) => format!("Lỗi: {e}"),
                    }
                };
                self.c.lock().unwrap().thong_bao = tb;
            }
            crate::chon_giong::KetQuaChon::LamMoiKho => {
                self.kho = cg::liet_ke();
            }
            crate::chon_giong::KetQuaChon::Khong | crate::chon_giong::KetQuaChon::NhaiGoc => {}
        }

        if !tb.is_empty() {
            ui.label(if tb.starts_with("Lỗi") {
                RichText::new(tb).color(Color32::LIGHT_RED)
            } else {
                RichText::new(tb)
            });
        }
    }
}
