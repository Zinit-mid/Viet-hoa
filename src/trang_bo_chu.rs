//! Trang "Bộ chữ tiếng Việt": tải gói bộ chữ khi cần, chọn bộ, xem thử, xuất ra thư mục người dùng chọn
//! (kèm hướng dẫn + giấy phép), và chạy các script ghép dấu / vẽ chữ bằng Python riêng của app.
//! Không cài thẳng vào game nào.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use crate::bo_chu_viet::{self as bc, BoChu, Loai, Viec};
use crate::kieu;

#[derive(Default)]
struct TinhHinh {
    dang_ban: bool,
    tien: Option<f32>,
    bao: String,
    loi: bool,
    /// cần đọc lại danh mục (vừa tải / nạp xong)
    nap_lai: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum CongCu {
    GhepTtf,
    GhepBmfont,
    TaoMoi,
    XuatTmp,
}

pub struct TrangBoChu {
    tt: Arc<Mutex<TinhHinh>>,
    ds: Option<Vec<BoChu>>,
    fonts: Vec<PathBuf>,
    loc: Option<Loai>,
    chon: Option<String>,
    font_chon: usize,
    // công cụ
    cong_cu: CongCu,
    file_vao: Option<PathBuf>,
    donor: usize,
    ep_hoa: f32,
    vien: u32,
    co: u32,
    bo_ky_tu: String,
    sdf: bool,
}

impl Default for TrangBoChu {
    fn default() -> Self {
        Self {
            tt: Arc::default(),
            ds: None,
            fonts: Vec::new(),
            loc: None,
            chon: None,
            font_chon: 0,
            cong_cu: CongCu::GhepTtf,
            file_vao: None,
            donor: 0,
            ep_hoa: 1.0,
            vien: 0,
            co: 32,
            bo_ky_tu: "day-du".into(),
            sdf: false,
        }
    }
}

fn ten_file(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Mở file bằng chương trình mặc định (ảnh xem thử).
fn mo_file(p: &Path) {
    let _ = std::process::Command::new("explorer").arg(p).spawn();
}

impl TrangBoChu {
    fn nap(&mut self) {
        let goc = bc::thu_muc();
        if bc::da_co(&goc) {
            self.ds = Some(bc::liet_ke(&goc));
            self.fonts = bc::fonts_goc(&goc);
            // font cho dấu mặc định: Noto Sans Bold (đủ dấu, nét trung tính)
            self.donor = self
                .fonts
                .iter()
                .position(|p| ten_file(p) == "NotoSans-Bold.ttf")
                .unwrap_or(0);
        } else {
            self.ds = Some(Vec::new());
            self.fonts.clear();
        }
    }

    /// Chạy việc nền; `f` trả về câu báo khi xong.
    fn nen(
        &self,
        ctx: &egui::Context,
        bao_dau: &str,
        f: impl FnOnce(&dyn Fn(&str), &dyn Fn(u64, u64)) -> anyhow::Result<String> + Send + 'static,
    ) {
        {
            let mut t = self.tt.lock().unwrap();
            *t = TinhHinh {
                dang_ban: true,
                bao: bao_dau.into(),
                ..Default::default()
            };
        }
        let (tt, ctx) = (self.tt.clone(), ctx.clone());
        std::thread::spawn(move || {
            let bao = |s: &str| {
                tt.lock().unwrap().bao = s.to_string();
                ctx.request_repaint();
            };
            let tien = |a: u64, b: u64| {
                if b > 0 {
                    tt.lock().unwrap().tien = Some(a as f32 / b as f32);
                    ctx.request_repaint();
                }
            };
            let kq = f(&bao, &tien);
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            t.tien = None;
            t.nap_lai = true;
            match kq {
                Ok(s) => t.bao = s,
                Err(e) => {
                    t.bao = format!("Lỗi: {e:#}");
                    t.loi = true;
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        if self.ds.is_none() || std::mem::take(&mut self.tt.lock().unwrap().nap_lai) {
            self.nap();
        }
        let goc = bc::thu_muc();
        let co_bo = bc::da_co(&goc);
        let ban = self.tt.lock().unwrap().dang_ban;

        kieu::khoi(ui, "BỘ CHỮ TIẾNG VIỆT", |ui| {
            ui.label("24 bộ chữ tiếng Việt vẽ sẵn (atlas PNG + BMFont .fnt + JSON + SDF), 12 font TTF đủ dấu (giấy phép OFL) và công cụ ghép dấu vào font của game. App chỉ xuất ra thư mục bạn chọn, KHÔNG sửa file game.");
            ui.add_space(4.0);
            if co_bo {
                ui.label(
                    RichText::new(format!("Đã có bộ chữ ở {}", goc.display())).color(kieu::OK),
                );
            } else {
                ui.label(
                    RichText::new(format!(
                        "Chưa tải bộ chữ (khoảng {:.1} MB, chỉ tải khi cần).",
                        bc::GOI_KICH as f64 / 1_048_576.0
                    ))
                    .color(kieu::VANG),
                );
            }
            ui.horizontal_wrapped(|ui| {
                let nhan = if co_bo {
                    "Tải lại bộ chữ"
                } else {
                    "Tải bộ chữ"
                };
                if ui.add_enabled(!ban, egui::Button::new(nhan)).clicked() {
                    self.nen(ui.ctx(), "Đang tải bộ chữ...", |_, tien| {
                        bc::tai(tien)?;
                        Ok("Đã tải và giải nén bộ chữ.".into())
                    });
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Nạp từ file zip..."))
                    .on_hover_text("Chọn bo-chu-viet.zip có sẵn trên máy (không cần mạng)")
                    .clicked()
                {
                    if let Some(z) = rfd::FileDialog::new()
                        .add_filter("Gói bộ chữ", &["zip"])
                        .pick_file()
                    {
                        self.nen(ui.ctx(), "Đang giải nén bộ chữ...", move |_, _| {
                            bc::nap_zip(&z, &bc::thu_muc())?;
                            Ok("Đã nạp bộ chữ từ file zip.".into())
                        });
                    }
                }
                if co_bo && ui.button("Mở thư mục bộ chữ").clicked() {
                    crate::duong_dan::mo_explorer(&goc);
                }
                if co_bo && ui.button("Hướng dẫn đầy đủ").clicked() {
                    let _ = std::process::Command::new("notepad")
                        .arg(goc.join("HUONG_DAN.md"))
                        .spawn();
                }
            });
            let t = self.tt.lock().unwrap();
            if t.dang_ban {
                ui.add(egui::ProgressBar::new(t.tien.unwrap_or(0.0)).show_percentage());
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(300));
            }
            if !t.bao.is_empty() {
                ui.label(RichText::new(&t.bao).color(if t.loi {
                    kieu::LOI_CHU
                } else {
                    kieu::CHU_PHU
                }));
            }
        });

        if !co_bo {
            return;
        }
        self.khoi_chon(ui, &goc, ban);
        self.khoi_font(ui, &goc, ban);
        self.khoi_cong_cu(ui, &goc, ban);
    }

    fn khoi_chon(&mut self, ui: &mut egui::Ui, goc: &Path, ban: bool) {
        kieu::khoi(ui, "CHỌN BỘ CHỮ", |ui| {
            ui.horizontal_wrapped(|ui| {
                if kieu::chip(ui, self.loc.is_none(), "Tất cả").clicked() {
                    self.loc = None;
                }
                for l in Loai::TAT_CA {
                    if kieu::chip(ui, self.loc == Some(l), l.ten()).clicked() {
                        self.loc = Some(l);
                    }
                }
            });
            ui.add_space(6.0);
            let ds = self.ds.clone().unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                for b in ds.iter().filter(|b| self.loc.is_none_or(|l| l == b.loai)) {
                    let chon = self.chon.as_deref() == Some(b.ten.as_str());
                    if ui.selectable_label(chon, &b.ten).clicked() {
                        self.chon = Some(b.ten.clone());
                    }
                }
            });
            let Some(b) = ds
                .iter()
                .find(|b| self.chon.as_deref() == Some(b.ten.as_str()))
            else {
                ui.label(
                    RichText::new("Chọn một bộ để xem dùng cho game nào.").color(kieu::CHU_MO),
                );
                return;
            };
            ui.add_space(8.0);
            ui.label(kieu::dam(format!("{} – {}", b.ten, b.loai.ten())));
            ui.label(RichText::new(b.loai.dung_cho()).color(kieu::CHU_PHU));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Xem thử").clicked() {
                    mo_file(&b.anh_xem_thu());
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Xuất ra thư mục..."))
                    .clicked()
                {
                    if let Some(d) = crate::duong_dan::chon_thu_muc_xuat(
                        "Chọn thư mục xuất bộ chữ (nên chọn ổ D: / E:)",
                        None,
                        false,
                        "Xuất bộ chữ",
                    ) {
                        let (goc, b) = (goc.to_path_buf(), b.clone());
                        self.nen(ui.ctx(), "Đang xuất...", move |_, _| {
                            let ra = bc::xuat(&goc, &b, &d)?;
                            crate::duong_dan::mo_explorer(&ra);
                            Ok(format!("Đã xuất {} ra {}", b.ten, ra.display()))
                        });
                    }
                }
            });
        });
    }

    fn khoi_font(&mut self, ui: &mut egui::Ui, goc: &Path, ban: bool) {
        kieu::khoi(ui, "FONT TTF ĐỦ CHỮ VIỆT", |ui| {
            ui.label("Cho game đọc font TTF/OTF (Unity Font, Unreal .ufont, Crimson Desert...): thay font game bằng font này, hoặc dùng làm font lấy dấu ở công cụ bên dưới. Cinzel KHÔNG có chữ Việt (chỉ để thử ghép dấu).");
            if self.fonts.is_empty() {
                return;
            }
            self.font_chon = self.font_chon.min(self.fonts.len() - 1);
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("bo_chu_font")
                    .selected_text(ten_file(&self.fonts[self.font_chon]))
                    .show_ui(ui, |ui| {
                        for (i, f) in self.fonts.iter().enumerate() {
                            ui.selectable_value(&mut self.font_chon, i, ten_file(f));
                        }
                    });
                if ui
                    .add_enabled(!ban, egui::Button::new("Xuất font ra thư mục..."))
                    .clicked()
                {
                    if let Some(d) = crate::duong_dan::chon_thu_muc_xuat(
                        "Chọn thư mục xuất font (nên chọn ổ D: / E:)",
                        None,
                        false,
                        "Xuất font",
                    ) {
                        let (goc, f) = (goc.to_path_buf(), self.fonts[self.font_chon].clone());
                        self.nen(ui.ctx(), "Đang xuất...", move |_, _| {
                            let ra = bc::xuat_font(&goc, &f, &d)?;
                            crate::duong_dan::mo_explorer(&ra);
                            Ok(format!("Đã xuất font ra {}", ra.display()))
                        });
                    }
                }
            });
        });
    }

    fn khoi_cong_cu(&mut self, ui: &mut egui::Ui, goc: &Path, ban: bool) {
        kieu::khoi(ui, "CÔNG CỤ GHÉP DẤU / VẼ CHỮ", |ui| {
            ui.label("Chạy bằng Python riêng của app (lần đầu tự cài pillow, fonttools, numpy, scipy). Kết quả ghi ra thư mục bạn chọn, kèm ảnh _xem_thu.png để kiểm trước khi đưa vào game.");
            let cu = self.cong_cu;
            kieu::chip_chon(
                ui,
                &mut self.cong_cu,
                &[
                    (CongCu::GhepTtf, "Ghép dấu vào font TTF của game"),
                    (CongCu::GhepBmfont, "Ghép dấu vào chữ bitmap của game"),
                    (CongCu::TaoMoi, "Vẽ bộ chữ mới"),
                    (CongCu::XuatTmp, "Đổi sang Unity TMP"),
                ],
            );
            if cu != self.cong_cu {
                self.file_vao = None;
            }
            ui.add_space(4.0);
            let (mo_ta, loc): (&str, &[&str]) = match self.cong_cu {
                CongCu::GhepTtf => ("Font TTF của game thiếu chữ Việt: giữ nét chữ game, dấu lấy từ font chọn bên dưới. Chỉ nhận TrueType tĩnh.", &["ttf"]),
                CongCu::GhepBmfont => ("Game có sẵn atlas chữ (không dấu): chọn file .fnt (text/XML) hoặc .json của game, giữ nguyên nét game, dấu lấy từ font chọn bên dưới.", &["fnt", "json"]),
                CongCu::TaoMoi => ("Vẽ atlas mới (PNG + .fnt + .json) từ font có chữ Việt. Để trống file thì dùng font đang chọn ở khối trên.", &["ttf", "otf"]),
                CongCu::XuatTmp => ("Đổi file .json của một bộ chữ (nên dùng bộ SDF) sang bảng glyph/character của Unity TextMeshPro.", &["json"]),
            };
            ui.label(RichText::new(mo_ta).color(kieu::CHU_PHU));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Chọn file...").clicked() {
                    if let Some(f) = rfd::FileDialog::new().add_filter("file", loc).pick_file() {
                        self.file_vao = Some(f);
                    }
                }
                ui.label(
                    self.file_vao
                        .as_deref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "chưa chọn".into()),
                );
            });
            if matches!(self.cong_cu, CongCu::GhepTtf | CongCu::GhepBmfont)
                && !self.fonts.is_empty()
            {
                self.donor = self.donor.min(self.fonts.len() - 1);
                ui.horizontal(|ui| {
                    ui.label("Font lấy dấu:");
                    egui::ComboBox::from_id_salt("bo_chu_donor")
                        .selected_text(ten_file(&self.fonts[self.donor]))
                        .show_ui(ui, |ui| {
                            for (i, f) in self.fonts.iter().enumerate() {
                                ui.selectable_value(&mut self.donor, i, ten_file(f));
                            }
                        });
                });
                ui.add(
                    egui::Slider::new(&mut self.ep_hoa, 0.6..=1.0)
                        .step_by(0.05)
                        .text("Ép dấu chữ HOA (giảm khi game cắt đầu dấu)"),
                );
            }
            if matches!(self.cong_cu, CongCu::GhepBmfont | CongCu::TaoMoi) {
                ui.add(egui::Slider::new(&mut self.vien, 0..=6).text("Viền (px)"));
            }
            if self.cong_cu == CongCu::TaoMoi {
                ui.add(egui::Slider::new(&mut self.co, 12..=96).text("Cỡ chữ (px)"));
                ui.horizontal(|ui| {
                    ui.label("Bộ ký tự:");
                    kieu::chip_chon(
                        ui,
                        &mut self.bo_ky_tu,
                        &[
                            ("day-du".to_string(), "Đầy đủ (310)"),
                            ("viet".to_string(), "Chỉ chữ Việt"),
                            ("co-ban".to_string(), "Cơ bản"),
                        ],
                    );
                });
                kieu::cong_tac_nho(ui, &mut self.sdf, "SDF (Unity TextMeshPro)");
            }
            let font_tao = self.fonts.get(self.font_chon).cloned();
            let can_file = self.cong_cu != CongCu::TaoMoi || font_tao.is_none();
            let du = !can_file || self.file_vao.is_some();
            if ui
                .add_enabled(!ban && du, egui::Button::new("Chạy và lưu ra thư mục..."))
                .clicked()
            {
                if let Some(d) = crate::duong_dan::chon_thu_muc_xuat(
                    "Chọn thư mục lưu kết quả bộ chữ / font (nên chọn ổ D: / E:)",
                    None,
                    false,
                    "Xuất font / bộ chữ",
                ) {
                    let vao = self.file_vao.clone().or(font_tao).unwrap_or_default();
                    let ten = vao
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "ket_qua".into());
                    let donor = self.fonts.get(self.donor).cloned().unwrap_or_default();
                    let viec = match self.cong_cu {
                        CongCu::GhepTtf => Viec::GhepTtf {
                            font: vao,
                            donor,
                            ep_hoa: self.ep_hoa,
                            ra: d.join(format!("{ten}_viet.ttf")),
                        },
                        CongCu::GhepBmfont => Viec::GhepBmfont {
                            fnt: vao,
                            donor,
                            vien: self.vien,
                            ep_hoa: self.ep_hoa,
                            ra: d.join(format!("{ten}_viet")),
                        },
                        CongCu::TaoMoi => Viec::TaoMoi {
                            font: vao,
                            co: self.co,
                            bo_ky_tu: self.bo_ky_tu.clone(),
                            vien: self.vien,
                            sdf: self.sdf,
                            ra: d.clone(),
                        },
                        CongCu::XuatTmp => Viec::XuatTmp {
                            json: vao,
                            ra: d.join(format!("{ten}_tmp.json")),
                        },
                    };
                    let goc = goc.to_path_buf();
                    self.nen(ui.ctx(), "Đang chuẩn bị...", move |bao, _| {
                        let ra = bc::chay(&goc, &viec, bao)?;
                        crate::duong_dan::mo_explorer(viec.ket_qua());
                        Ok(format!("Xong. {ra}"))
                    });
                }
            }
            if ban {
                ui.label(
                    RichText::new("Đang có việc chạy – xem tình hình ở khối trên cùng.")
                        .color(Color32::GRAY),
                );
            }
        });
    }
}
