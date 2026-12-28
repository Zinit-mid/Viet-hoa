//! Trang Sửa bản dịch: xem / sửa từng câu trong bộ nhớ dịch của game hoặc phim, tìm & thay hàng loạt,
//! từ điển tên riêng + từ điển sửa bản dịch (áp dụng cho mọi lần dịch sau, cả offline lẫn Claude).

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText};
use egui_table::{CellInfo, Column, HeaderCellInfo, HeaderRow, Table, TableDelegate};
use serde_json::{Map, Value};

use crate::duong_dan;
use crate::kieu as k;
use crate::viet_hoa::viec_dich::the_cua;

struct Muc {
    en: String,
    vi: String,
    goc: String,
}

#[derive(Default)]
struct TuDien {
    ten_rieng: String,
    sua: String,
    mo: bool,
}

pub struct TrangSuaDich {
    nguon: Vec<(String, PathBuf)>,
    chon: Option<usize>,
    muc: Vec<Muc>,
    tim: String,
    chi_sua: bool,
    chi_giong: bool,
    chi_the: bool,
    loc: Vec<usize>,
    khoa_loc: (String, bool, bool, bool, usize),
    doi: usize,
    thay_tim: String,
    thay_bang: String,
    ghi_td: bool,
    mo_thay: bool,
    tb: String,
    td: TuDien,
}

fn tep_tu_dien() -> PathBuf {
    duong_dan::file_du_lieu("tu_dien.json")
}

/// Các file bộ nhớ dịch dạng {tiếng Anh: tiếng Việt} trên máy: game, phim.
fn tim_nguon() -> Vec<(String, PathBuf)> {
    let mut ra = Vec::new();
    let mut quet = |goc: PathBuf, nhan: &str| {
        for e in std::fs::read_dir(goc).into_iter().flatten().flatten() {
            let p = e.path().join("bo_nho_dich.json");
            if p.is_file() {
                let ten = e.file_name().to_string_lossy().into_owned();
                let kich = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0) / 1024;
                if kich > 1 {
                    ra.push((format!("{nhan}: {ten} ({kich} KB)"), p));
                }
            }
        }
    };
    quet(duong_dan::viet_hoa_game(), "Game");
    quet(
        duong_dan::goc().join("DichGame_AI").join("phu_de_phim"),
        "Phim",
    );
    ra
}

fn doc_muc(p: &Path) -> Result<Vec<Muc>, String> {
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
    let o = v
        .as_object()
        .ok_or("file không đúng dạng {tiếng Anh: tiếng Việt}")?;
    Ok(o.iter()
        .filter_map(|(k, v)| {
            Some(Muc {
                en: k.clone(),
                vi: v.as_str()?.to_string(),
                goc: v.as_str()?.to_string(),
            })
        })
        .collect())
}

impl Default for TrangSuaDich {
    fn default() -> Self {
        Self {
            nguon: tim_nguon(),
            chon: None,
            muc: Vec::new(),
            tim: String::new(),
            chi_sua: false,
            chi_giong: false,
            chi_the: false,
            loc: Vec::new(),
            khoa_loc: Default::default(),
            doi: 0,
            thay_tim: String::new(),
            thay_bang: String::new(),
            ghi_td: true,
            mo_thay: false,
            tb: String::new(),
            td: TuDien::default(),
        }
    }
}

fn nap_tu_dien() -> (String, String) {
    let v: Value = std::fs::read(tep_tu_dien())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let ten = v
        .get("ten_rieng")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let sua = v
        .get("sua_ban_dich")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(a, b)| Some(format!("{a} => {}", b.as_str()?)))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    (ten, sua)
}

fn luu_tu_dien(ten: &str, sua: &str) -> Result<(), String> {
    let mut v: Value = std::fs::read(tep_tu_dien())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    let o = v.as_object_mut().ok_or("tu_dien.json hỏng")?;
    o.insert(
        "ten_rieng".into(),
        ten.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(Value::from)
            .collect::<Vec<_>>()
            .into(),
    );
    let mut m = Map::new();
    for l in sua.lines() {
        if let Some((a, b)) = l.split_once("=>") {
            if !a.trim().is_empty() {
                m.insert(a.trim().into(), b.trim().into());
            }
        }
    }
    o.insert("sua_ban_dich".into(), Value::Object(m));
    duong_dan::ghi_file(
        &tep_tu_dien(),
        &serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    crate::dich::nap_lai_tu_dien();
    Ok(())
}

fn the(ui: &mut egui::Ui, tieu_de: &str, noi: impl FnOnce(&mut egui::Ui)) {
    crate::kieu::khoi(ui, tieu_de, noi);
}

impl TrangSuaDich {
    fn mo(&mut self, i: usize) {
        self.chon = Some(i);
        self.tb = match doc_muc(&self.nguon[i].1) {
            Ok(m) => {
                let n = m.len();
                self.muc = m;
                format!("Đã mở {n} câu.")
            }
            Err(e) => {
                self.muc.clear();
                format!("Lỗi: {e}")
            }
        };
        self.doi += 1;
    }

    fn so_sua(&self) -> usize {
        self.muc.iter().filter(|m| m.vi != m.goc).count()
    }

    fn luu(&mut self) {
        let Some(i) = self.chon else { return };
        let p = self.nguon[i].1.clone();
        let sao = PathBuf::from(format!("{}.truoc_sua", p.display()));
        if !sao.exists() {
            let _ = std::fs::copy(&p, &sao);
        }
        let o: Map<String, Value> = self
            .muc
            .iter()
            .map(|m| (m.en.clone(), Value::from(m.vi.clone())))
            .collect();
        self.tb = match serde_json::to_vec(&Value::Object(o))
            .map_err(|e| e.to_string())
            .and_then(|b| duong_dan::ghi_file(&p, &b).map_err(|e| e.to_string()))
        {
            Ok(()) => {
                let n = self.so_sua();
                for m in &mut self.muc {
                    m.goc = m.vi.clone();
                }
                format!("Đã lưu {n} câu đã sửa (bản cũ giữ ở .truoc_sua). Lần dịch / cài sau sẽ dùng bản này.")
            }
            Err(e) => format!("Lỗi lưu: {e}"),
        };
    }

    fn cap_nhat_loc(&mut self) {
        let k = (
            self.tim.clone(),
            self.chi_sua,
            self.chi_giong,
            self.chi_the,
            self.doi,
        );
        if k == self.khoa_loc {
            return;
        }
        let q = self.tim.to_lowercase();
        self.loc = self
            .muc
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                (!self.chi_sua || m.vi != m.goc)
                    && (!self.chi_giong || m.vi == m.en)
                    && (!self.chi_the || the_cua(&m.en) != the_cua(&m.vi))
                    && (q.is_empty()
                        || m.en.to_lowercase().contains(&q)
                        || m.vi.to_lowercase().contains(&q))
            })
            .map(|(i, _)| i)
            .collect();
        self.khoa_loc = k;
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        // Thanh tiêu đề + chọn nguồn gọn chuẩn Rerun Studio
        ui.horizontal_wrapped(|ui| {
            ui.label(k::dam("Sửa bản dịch").size(18.0).color(k::CHU));
            ui.add_space(6.0);
            let ten = self
                .chon
                .map(|i| self.nguon[i].0.clone())
                .unwrap_or_else(|| "Chọn nguồn game / phim…".into());
            let mut moi = None;
            egui::ComboBox::from_id_salt("sd_nguon")
                .selected_text(ten)
                .width(320.0)
                .show_ui(ui, |ui| {
                    for (i, (t, _)) in self.nguon.iter().enumerate() {
                        if ui.selectable_label(self.chon == Some(i), t).clicked() {
                            moi = Some(i);
                        }
                    }
                });
            if let Some(i) = moi {
                self.mo(i);
            }
            if k::pill_phu(ui, "Mở file khác…", true).clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Bộ nhớ dịch", &["json"])
                    .pick_file()
                {
                    self.nguon.push((format!("Tệp: {}", p.display()), p));
                    let i = self.nguon.len() - 1;
                    self.mo(i);
                }
            }
            if k::pill_phu(ui, "Quét lại", true).clicked() {
                self.nguon = tim_nguon();
                self.chon = None;
                self.muc.clear();
                self.doi += 1;
            }
            if k::chip(ui, self.mo_thay, "Tìm & thay").clicked() {
                self.mo_thay = !self.mo_thay;
            }
            if k::chip(ui, self.td.mo, "Từ điển").clicked() {
                self.td.mo = !self.td.mo;
                if self.td.mo {
                    (self.td.ten_rieng, self.td.sua) = nap_tu_dien();
                }
            }
        });

        if !self.tb.is_empty() {
            ui.add_space(4.0);
            ui.label(if self.tb.starts_with("Lỗi") {
                RichText::new(&self.tb).size(12.5).color(k::LOI_CHU)
            } else {
                RichText::new(&self.tb).size(12.5).color(k::OK)
            });
        }

        if self.td.mo {
            ui.add_space(6.0);
            the(ui, "TỪ ĐIỂN (áp dụng cho mọi lần dịch sau)", |ui| {
                ui.columns(2, |cols| {
                    cols[0].label(
                        RichText::new("Tên riêng giữ nguyên tiếng Anh (mỗi dòng một tên):")
                            .size(12.5)
                            .color(k::CHU_PHU),
                    );
                    cols[0].add(
                        egui::TextEdit::multiline(&mut self.td.ten_rieng)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    );
                    cols[1].label(
                        RichText::new("Sửa bản dịch (mỗi dòng: chữ sai => chữ đúng):")
                            .size(12.5)
                            .color(k::CHU_PHU),
                    );
                    cols[1].add(
                        egui::TextEdit::multiline(&mut self.td.sua)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.add_space(6.0);
                if k::pill(ui, "Lưu từ điển", k::TIM, true).clicked() {
                    self.tb = match luu_tu_dien(&self.td.ten_rieng, &self.td.sua) {
                        Ok(()) => "Đã lưu từ điển – dùng ngay cho các lần dịch sau (câu đã dịch rồi thì dùng Tìm & thay).".into(),
                        Err(e) => format!("Lỗi: {e}"),
                    };
                }
            });
        }

        if self.muc.is_empty() {
            ui.add_space(16.0);
            k::kinh_khung().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(
                        "Chọn game hoặc phim đã dịch ở thanh trên để mở bảng sửa bản dịch (hỗ trợ hàng chục nghìn dòng mượt mà với egui_table).",
                    )
                    .color(k::CHU_PHU),
                );
            });
            return;
        }

        ui.add_space(6.0);
        let sua = self.so_sua();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.tim)
                    .desired_width(240.0)
                    .hint_text("🔍 Tìm chữ gốc hoặc bản dịch…"),
            );
            k::cong_tac(ui, &mut self.chi_sua, "Vừa sửa");
            k::cong_tac(ui, &mut self.chi_giong, "Giống gốc");
            k::cong_tac(ui, &mut self.chi_the, "Lệch thẻ ⚠");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if k::pill(
                    ui,
                    &format!("Lưu ({sua} câu sửa)"),
                    k::OK,
                    sua > 0,
                )
                .clicked()
                {
                    self.luu();
                }
                ui.label(
                    RichText::new(format!("{} / {} câu", self.loc.len(), self.muc.len()))
                        .family(egui::FontFamily::Monospace)
                        .size(12.5)
                        .color(k::CHU_MO),
                );
            });
        });
        self.cap_nhat_loc();

        if self.mo_thay {
            ui.add_space(6.0);
            the(
                ui,
                "TÌM & THAY HÀNG LOẠT (trong bản dịch tiếng Việt)",
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.thay_tim)
                                .desired_width(190.0)
                                .hint_text("chữ sai"),
                        );
                        ui.label(RichText::new("→").color(k::CHU_MO));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.thay_bang)
                                .desired_width(190.0)
                                .hint_text("chữ đúng"),
                        );
                        let n = if self.thay_tim.is_empty() {
                            0
                        } else {
                            self.muc
                                .iter()
                                .filter(|m| m.vi.contains(&self.thay_tim))
                                .count()
                        };
                        ui.label(
                            RichText::new(format!("{n} câu khớp"))
                                .family(egui::FontFamily::Monospace)
                                .size(12.5)
                                .color(if n > 0 { k::VANG } else { k::CHU_MO }),
                        );
                        k::cong_tac(ui, &mut self.ghi_td, "Nhớ vào từ điển");
                        if k::pill(ui, "Thay tất cả", k::CAM, n > 0).clicked() {
                            for m in &mut self.muc {
                                if m.vi.contains(&self.thay_tim) {
                                    m.vi = m.vi.replace(&self.thay_tim, &self.thay_bang);
                                }
                            }
                            self.doi += 1;
                            self.tb = format!("Đã thay trong {n} câu – nhớ bấm Lưu.");
                            if self.ghi_td {
                                let (ten, mut sua) = nap_tu_dien();
                                sua.push_str(&format!("\n{} => {}", self.thay_tim, self.thay_bang));
                                if let Err(e) = luu_tu_dien(&ten, &sua) {
                                    self.tb = format!("Lỗi ghi từ điển: {e}");
                                }
                            }
                        }
                    });
                },
            );
        }

        ui.add_space(6.0);

        // Bảng hiệu năng cao chuẩn Rerun (egui_table) chiếm trọn chiều cao còn lại
        let avail_w = ui.available_width().max(640.0);
        let col_idx_w = 54.0;
        let col_st_w = 96.0;
        let col_text_w = ((avail_w - col_idx_w - col_st_w - 24.0) * 0.5).max(200.0);

        egui::Frame::NONE
            .fill(k::NEN_THE)
            .stroke(egui::Stroke::new(1.0_f32, k::VIEN))
            .corner_radius(egui::CornerRadius::same(6))
            .show(ui, |ui| {
                let mut delegate = BangDichDelegate {
                    muc: &mut self.muc,
                    loc: &self.loc,
                };
                Table::new()
                    .id_salt("bang_sua_dich")
                    .num_rows(delegate.loc.len() as u64)
                    .columns(vec![
                        Column::new(col_idx_w).range(44.0..=80.0).resizable(false),
                        Column::new(col_text_w).range(160.0..=1200.0).resizable(true),
                        Column::new(col_text_w).range(200.0..=1400.0).resizable(true),
                        Column::new(col_st_w).range(80.0..=140.0).resizable(false),
                    ])
                    .num_sticky_cols(1)
                    .headers(vec![HeaderRow::new(28.0)])
                    .show(ui, &mut delegate);
            });
    }
}

struct BangDichDelegate<'a> {
    muc: &'a mut [Muc],
    loc: &'a [usize],
}

impl TableDelegate for BangDichDelegate<'_> {
    fn header_cell_ui(&mut self, ui: &mut egui::Ui, cell: &HeaderCellInfo) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, k::NEN);
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            egui::Stroke::new(1.0_f32, k::VIEN),
        );
        let label = match cell.col_range.start {
            0 => "#",
            1 => "BẢN GỐC",
            2 => "BẢN DỊCH TIẾNG VIỆT",
            3 => "TRẠNG THÁI",
            _ => "",
        };
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            ui.label(
                k::dam(label)
                    .size(11.5)
                    .color(k::CHU_MO)
                    .extra_letter_spacing(0.6),
            );
        });
    }

    fn cell_ui(&mut self, ui: &mut egui::Ui, cell: &CellInfo) {
        let row = cell.row_nr as usize;
        let Some(&idx) = self.loc.get(row) else {
            return;
        };
        let m = &mut self.muc[idx];
        let sua = m.vi != m.goc;
        let lech = the_cua(&m.en) != the_cua(&m.vi);

        let rect = ui.max_rect();
        let bg = if lech {
            k::a(k::VANG, 22)
        } else if sua {
            k::a(k::OK, 16)
        } else if row % 2 == 1 {
            Color32::from_rgb(24, 24, 27)
        } else {
            k::NEN_THE
        };
        ui.painter().rect_filled(rect, 0.0, bg);
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            egui::Stroke::new(0.5_f32, k::a(k::VIEN, 140)),
        );

        match cell.col_nr {
            0 => {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("{}", idx + 1))
                            .family(egui::FontFamily::Monospace)
                            .size(12.0)
                            .color(k::CHU_MO),
                    );
                });
            }
            1 => {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    let resp = ui.add(
                        egui::Label::new(RichText::new(&m.en).size(13.0).color(k::CHU_PHU))
                            .truncate(),
                    );
                    if m.en.len() > 48 {
                        resp.on_hover_text(&m.en);
                    }
                });
            }
            2 => {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut m.vi)
                            .frame(false)
                            .desired_width((ui.available_width() - 8.0).max(80.0)),
                    );
                });
            }
            3 => {
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    if lech {
                        ui.label(RichText::new("⚠ lệch thẻ").size(12.0).color(k::VANG))
                            .on_hover_text(
                                "Thẻ {..} <..> [..] khác bản gốc – game có thể lỗi",
                            );
                    } else if sua {
                        ui.label(RichText::new("● đã sửa").size(12.0).color(k::OK));
                    } else {
                        ui.label(RichText::new("○ gốc").size(12.0).color(k::CHU_MO));
                    }
                });
            }
            _ => {}
        }
    }

    fn default_row_height(&self) -> f32 {
        30.0
    }
}
