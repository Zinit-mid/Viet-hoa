//! Cửa sổ bảng chọn giọng cỡ lớn (3 cột từ trên xuống, có tìm kiếm, lọc Nam/Nữ và nút ▶ nghe thử).
//! Dùng chung cho trang Clone giọng (mục 4. Gán giọng cho nhân vật) và trang Lồng tiếng game.

use eframe::egui::{self, RichText};
use viet_hoa_core::chia_giong::{phan_loai_giong, GioiTinh};

use crate::giong_doc;
use crate::viet_hoa::clone_giong as cg;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KetQuaChon {
    Khong,
    Chon(String),
    NhaiGoc,
    LamMoiKho,
}

#[derive(Default)]
pub struct BangChonGiong {
    pub mo: bool,
    pub tieu_de: String,
    pub dang_chon: Option<String>,
    pub cho_nhai_goc: bool,
    tim: String,
    /// 0 = tất cả, 1 = nam, 2 = nữ
    loc_gioi: u8,
}

impl BangChonGiong {
    pub fn mo_bang(
        &mut self,
        tieu_de: impl Into<String>,
        hien_tai: Option<String>,
        cho_nhai_goc: bool,
    ) {
        self.mo = true;
        self.tieu_de = tieu_de.into();
        self.dang_chon = hien_tai;
        self.cho_nhai_goc = cho_nhai_goc;
    }

    pub fn ve(&mut self, ctx: &egui::Context, kho: &[String]) -> KetQuaChon {
        if !self.mo {
            return KetQuaChon::Khong;
        }
        let mut mo = self.mo;
        let mut dong = false;
        let mut kq = KetQuaChon::Khong;
        let tieu_de = if self.tieu_de.is_empty() {
            "Chọn giọng trong kho".to_string()
        } else {
            self.tieu_de.clone()
        };

        egui::Window::new(tieu_de)
            .id(egui::Id::new("bang_chon_giong_lon"))
            .order(egui::Order::Foreground)
            .open(&mut mo)
            .collapsible(false)
            .resizable(true)
            .default_size([900.0, 580.0])
            .min_width(660.0)
            .min_height(400.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Tìm:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.tim)
                            .desired_width(220.0)
                            .hint_text("gõ tên giọng..."),
                    );
                    if !self.tim.is_empty() && ui.small_button("✕").clicked() {
                        self.tim.clear();
                    }
                    ui.separator();
                    ui.selectable_value(&mut self.loc_gioi, 0, "Tất cả");
                    ui.selectable_value(&mut self.loc_gioi, 1, "Nam");
                    ui.selectable_value(&mut self.loc_gioi, 2, "Nữ");
                    ui.separator();
                    if ui.button("Làm mới kho").clicked() {
                        kq = KetQuaChon::LamMoiKho;
                    }
                    if self.cho_nhai_goc
                        && ui
                            .button("Dùng nhái giọng gốc")
                            .on_hover_text("Bỏ gán giọng cố định, để app tự nhái giọng gốc trong game")
                            .clicked()
                    {
                        kq = KetQuaChon::NhaiGoc;
                        dong = true;
                    }
                });

                let tu_khoa = self.tim.trim().to_lowercase();
                let loc: Vec<&String> = kho
                    .iter()
                    .filter(|f| {
                        if !tu_khoa.is_empty() && !f.to_lowercase().contains(&tu_khoa) {
                            return false;
                        }
                        if self.loc_gioi != 0 {
                            let g = phan_loai_giong(f, None).gioi_tinh;
                            match self.loc_gioi {
                                1 if g != GioiTinh::Nam => return false,
                                2 if g != GioiTinh::Nu => return false,
                                _ => {}
                            }
                        }
                        true
                    })
                    .collect();

                ui.label(
                    RichText::new(format!(
                        "Hiển thị {}/{} giọng — bấm ▶ để nghe thử, bấm tên để chọn (nhấp đúp để gán ngay).",
                        loc.len(),
                        kho.len()
                    ))
                    .small()
                    .weak(),
                );
                ui.separator();

                let chieu_cao = (ui.available_height() - 48.0).max(200.0);
                egui::ScrollArea::vertical()
                    .max_height(chieu_cao)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if loc.is_empty() {
                            ui.label(RichText::new("Không có giọng nào phù hợp.").weak());
                            return;
                        }
                        let so_cot = 3usize;
                        let so_dong = loc.len().div_ceil(so_cot);
                        ui.columns(so_cot, |cols| {
                            for (cot_idx, col_ui) in cols.iter_mut().enumerate() {
                                let bat_dau = cot_idx * so_dong;
                                if bat_dau >= loc.len() {
                                    continue;
                                }
                                let ket_thuc = (bat_dau + so_dong).min(loc.len());
                                for &ten_file in &loc[bat_dau..ket_thuc] {
                                    col_ui.horizontal(|ui| {
                                        if ui
                                            .small_button("▶")
                                            .on_hover_text("Nghe thử giọng mẫu")
                                            .clicked()
                                        {
                                            giong_doc::phat_wav(&cg::kho_giong().join(ten_file));
                                        }
                                        let dang = self.dang_chon.as_deref() == Some(ten_file.as_str());
                                        let nhan = ten_file.trim_end_matches(".wav");
                                        let r = ui
                                            .selectable_label(dang, nhan)
                                            .on_hover_text(ten_file);
                                        if r.clicked() {
                                            self.dang_chon = Some(ten_file.clone());
                                        }
                                        if r.double_clicked() {
                                            self.dang_chon = Some(ten_file.clone());
                                            kq = KetQuaChon::Chon(ten_file.clone());
                                            dong = true;
                                        }
                                    });
                                }
                            }
                        });
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    let hien = self
                        .dang_chon
                        .as_deref()
                        .unwrap_or("chưa chọn giọng nào");
                    ui.label(RichText::new(format!("Đang chọn: {hien}")).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Đóng").clicked() {
                            dong = true;
                        }
                        if ui
                            .add_enabled(
                                self.dang_chon.is_some(),
                                egui::Button::new(RichText::new("Gán giọng này").strong()),
                            )
                            .clicked()
                        {
                            if let Some(f) = self.dang_chon.clone() {
                                kq = KetQuaChon::Chon(f);
                                dong = true;
                            }
                        }
                    });
                });
            });

        self.mo = mo && !dong;
        kq
    }
}
