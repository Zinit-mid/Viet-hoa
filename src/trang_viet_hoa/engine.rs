//! Thẻ Việt hóa cho game theo engine phổ biến: RPG Maker MV / MZ, Ren'Py, Unreal Engine (.pak) và Godot (.pck).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use super::{chay_nen, the, TienTrinh, TrangVietHoa};
use crate::dich;
use crate::duong_dan;
use crate::viet_hoa::godot::{self, GodotPck};
use crate::viet_hoa::renpy::{self, RenPy};
use crate::viet_hoa::rpg_maker::{self, RpgMaker};
use crate::viet_hoa::unreal::{self, UnrealPak};
use crate::viet_hoa::viec_dich::{BaoCao, ViecDich};

pub(super) enum GameEngine {
    Rm(RpgMaker),
    Rp(RenPy),
    Ue(UnrealPak),
    Gd(GodotPck),
}

/// (số câu bộ nhớ, (tổng, đã, còn, ký tự còn), USD ước tính, đang cài)
pub(super) type TkEng = (usize, (usize, usize, usize, usize), f64, bool);

/// Loại engine nhận ra được trong thư mục game (để hiện nút).
pub(super) fn loai_engine(thu_muc: &Path) -> Option<&'static str> {
    if let Some((b, _)) = rpg_maker::nhan_dang(thu_muc) {
        return Some(b.ten());
    }
    if renpy::nhan_dang(thu_muc) {
        return Some("Ren'Py");
    }
    if unreal::nhan_dang(thu_muc).is_some() {
        return Some("Unreal Engine");
    }
    godot::nhan_dang(thu_muc).map(|_| "Godot")
}

impl GameEngine {
    fn ten(&self) -> &'static str {
        match self {
            GameEngine::Rm(x) => x.ban.ten(),
            GameEngine::Rp(_) => "Ren'Py",
            GameEngine::Ue(_) => "Unreal Engine",
            GameEngine::Gd(_) => "Godot",
        }
    }
    fn viec(&self) -> &ViecDich {
        match self {
            GameEngine::Rm(x) => &x.viec,
            GameEngine::Rp(x) => &x.viec,
            GameEngine::Ue(x) => &x.viec,
            GameEngine::Gd(x) => &x.viec,
        }
    }
    fn viec_mut(&mut self) -> &mut ViecDich {
        match self {
            GameEngine::Rm(x) => &mut x.viec,
            GameEngine::Rp(x) => &mut x.viec,
            GameEngine::Ue(x) => &mut x.viec,
            GameEngine::Gd(x) => &mut x.viec,
        }
    }
    fn cau_can_dich(&self) -> Vec<String> {
        match self {
            GameEngine::Rm(x) => x.cau_can_dich(),
            GameEngine::Rp(x) => x.cau_can_dich(),
            GameEngine::Ue(x) => x.cau_can_dich(),
            GameEngine::Gd(x) => x.cau_can_dich(),
        }
    }
    fn thong_ke(&self) -> (usize, usize, usize, usize) {
        match self {
            GameEngine::Rm(x) => x.thong_ke(),
            GameEngine::Rp(x) => x.thong_ke(),
            GameEngine::Ue(x) => x.thong_ke(),
            GameEngine::Gd(x) => x.thong_ke(),
        }
    }
    fn da_cai(&self) -> bool {
        match self {
            GameEngine::Rm(x) => x.da_cai(),
            GameEngine::Rp(x) => x.da_cai(),
            GameEngine::Ue(x) => x.da_cai(),
            GameEngine::Gd(x) => x.da_cai(),
        }
    }
    fn cai(&mut self, font: bool, bao: &dyn Fn(&str)) -> anyhow::Result<String> {
        match self {
            GameEngine::Rm(x) => {
                x.cai(font, bao)?;
                Ok(x.ket_qua_cai.clone())
            }
            GameEngine::Rp(x) => {
                x.cai(font)?;
                Ok(x.ket_qua_cai.clone())
            }
            GameEngine::Ue(x) => {
                x.cai(font, bao)?;
                Ok(x.ket_qua_cai.clone())
            }
            GameEngine::Gd(x) => {
                x.cai(bao)?;
                Ok(x.ket_qua_cai.clone())
            }
        }
    }
    fn go(&self) -> anyhow::Result<usize> {
        match self {
            GameEngine::Rm(x) => x.go(),
            GameEngine::Rp(x) => x.go(),
            GameEngine::Ue(x) => x.go(),
            GameEngine::Gd(x) => x.go(),
        }
    }
}

impl TrangVietHoa {
    fn chay_eng(
        &self,
        ten: &str,
        viec: impl FnOnce(&mut GameEngine, &super::BaoTt) -> Result<String, String> + Send + 'static,
    ) {
        let Some(o) = self.eng.clone() else { return };
        chay_nen(&self.tt, o, ten, move |x, bc| match x.as_mut() {
            Some(x) => viec(x, bc),
            None => Err("chưa đọc xong chữ của game".into()),
        });
    }

    /// Mở game RPG Maker / Ren'Py: đọc chữ ở luồng nền. `doc_lai`: Ren'Py chạy lại engine để trích.
    pub(super) fn mo_eng(&mut self, i: usize, doc_lai: bool) {
        let g = &self.games.as_ref().unwrap()[i];
        let (thu_muc, ten) = (g.thu_muc.clone(), g.ten.clone());
        self.chon = Some(i);
        self.viec = None;
        self.cd = None;
        self.tr = None;
        self.eng_tk = None;
        self.eng_aes = unreal::doc_khoa_aes_luu(&thu_muc);
        self.hoi_go = false;
        *self.tt.lock().unwrap() = TienTrinh::default();
        let o = Arc::new(Mutex::new(None));
        self.eng = Some(o.clone());
        let dung = Arc::new(AtomicBool::new(false));
        self.dung = dung.clone();
        *self.dung_g.lock().unwrap() = self.dung.clone();
        chay_nen(
            &self.tt,
            o,
            "Đang đọc chữ của game",
            move |x, bc| {
                let v = if rpg_maker::nhan_dang(&thu_muc).is_some() {
                    GameEngine::Rm(RpgMaker::nap(&thu_muc, &ten).map_err(|e| e.to_string())?)
                } else if renpy::nhan_dang(&thu_muc) {
                    GameEngine::Rp(
                        RenPy::nap(&thu_muc, &ten, doc_lai, &dung, &|s| bc.bao(s))
                            .map_err(|e| format!("{e:#}"))?,
                    )
                } else if unreal::nhan_dang(&thu_muc).is_some() {
                    GameEngine::Ue(
                        UnrealPak::nap(&thu_muc, &ten, &|s| bc.bao(s))
                            .map_err(|e| format!("{e:#}"))?,
                    )
                } else {
                    GameEngine::Gd(
                        GodotPck::nap(&thu_muc, &ten, &|s| bc.bao(s))
                            .map_err(|e| format!("{e:#}"))?,
                    )
                };
                *x = Some(v);
                Ok(String::new())
            },
        );
    }

    pub(super) fn ve_eng(&mut self, ui: &mut egui::Ui) {
        let Some(o) = self.eng.clone() else { return };
        let ban = self.dang_ban();
        let Ok(g) = o.try_lock() else {
            ui.label(RichText::new("Đang làm việc nền...").weak());
            return;
        };
        let Some(x) = g.as_ref() else {
            if !ban {
                ui.label(
                    RichText::new("Chưa đọc được chữ của game (xem lỗi ở trên).")
                        .color(Color32::LIGHT_RED),
                );
                let goc_ue = self
                    .chon
                    .and_then(|i| self.games.as_ref()?.get(i))
                    .filter(|gm| unreal::nhan_dang(&gm.thu_muc).is_some())
                    .map(|gm| gm.thu_muc.clone());
                if let Some(goc) = goc_ue {
                    ui.horizontal(|ui| {
                        ui.label("Khóa AES (nếu pak mã hóa):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.eng_aes)
                                .hint_text("0x... (64 ký tự hex, để trống nếu không mã hóa)")
                                .desired_width(340.0),
                        );
                        if !self.eng_aes.is_empty() && ui.button("Xóa").clicked() {
                            self.eng_aes.clear();
                            unreal::luu_khoa_aes(&goc, "");
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Lưu khóa & thử đọc lại").clicked() {
                            unreal::luu_khoa_aes(&goc, &self.eng_aes);
                            self.eng_mo_lai = true;
                        }
                        if ui
                            .add_enabled(
                                !ban,
                                egui::Button::new("Tự tìm khóa AES từ file .exe"),
                            )
                            .on_hover_text("Quét file *-Win64-Shipping.exe của game để tự tìm và kiểm chứng khóa AES-256")
                            .clicked()
                        {
                            let goc2 = goc.clone();
                            let tt = self.tt.clone();
                            let o_tam = Arc::new(Mutex::new(()));
                            chay_nen(&tt, o_tam, "Đang tìm khóa AES trong .exe", move |_, bc| {
                                let paks = unreal::nhan_dang(&goc2)
                                    .ok_or_else(|| "không thấy file .pak nào trong thư mục game".to_string())?;
                                let pak_ma_hoa = paks
                                    .iter()
                                    .find(|p| {
                                        viet_hoa_core::unreal_pak::Pak::khoi_chi_muc_ma_hoa(p)
                                            .ok()
                                            .flatten()
                                            .is_some()
                                    })
                                    .cloned()
                                    .ok_or_else(|| "không thấy file .pak nào bị mã hóa chỉ mục".to_string())?;
                                let exes = viet_hoa_core::unreal_aes::tim_file_exe_game(&goc2);
                                if exes.is_empty() {
                                    return Err("không tìm thấy file *-Win64-Shipping.exe trong thư mục game".into());
                                }
                                for exe in &exes {
                                    if let Some(k) = viet_hoa_core::unreal_aes::tim_khoa_aes_trong_exe(
                                        exe,
                                        &pak_ma_hoa,
                                        &|s| bc.bao(s),
                                    )
                                    .map_err(|e| format!("{e:#}"))?
                                    {
                                        let hex = viet_hoa_core::unreal_aes::dinh_dang_khoa(&k);
                                        unreal::luu_khoa_aes(&goc2, &hex);
                                        return Ok(format!(
                                            "Đã tìm thấy và lưu khóa AES: {hex}. Bấm \"Lưu khóa & thử đọc lại\" để nạp chữ game ngay!"
                                        ));
                                    }
                                }
                                Err("Không tìm thấy khóa AES tĩnh trong file .exe (có thể file .exe bị bảo vệ/nén). Hãy dán khóa AES từ cộng đồng FModel/Gildor vào ô trên.".into())
                            });
                        }
                        if let Some(paks_dir) = crate::viet_hoa::retoc::tim_iostore(&goc) {
                            let nhan = if crate::viet_hoa::retoc::co_san() {
                                "Giải nén chữ UE5 IoStore (retoc – chỉ Localization)..."
                            } else {
                                "Tải retoc & giải nén chữ UE5 IoStore (chỉ Localization)..."
                            };
                            if ui.button(nhan).clicked() {
                                if let Some(ra) = crate::duong_dan::chon_thu_muc_xuat(
                                    "Chọn thư mục chứa file chữ giải nén từ IoStore (ổ D: / E:)",
                                    None,
                                    true,
                                    "Giải nén UE5 IoStore (retoc)",
                                ) {
                                    let khoa = self.eng_aes.clone();
                                    let tt = self.tt.clone();
                                    let dung = self.dung.clone();
                                    dung.store(false, std::sync::atomic::Ordering::Relaxed);
                                    let o_tam = Arc::new(Mutex::new(()));
                                    chay_nen(&tt, o_tam, "Đang chạy retoc (UE5 IoStore)", move |_, bc| {
                                        crate::viet_hoa::retoc::giai_nen_iostore(
                                            &paks_dir,
                                            &ra,
                                            Some(&khoa),
                                            Some("Localization"),
                                            &dung,
                                            &|s| bc.bao(s),
                                        )
                                        .map_err(|e| format!("{e:#}"))?;
                                        Ok(format!(
                                            "Đã giải nén phần Localization từ IoStore vào {}. Bạn có thể mở thư mục đó trong tab Dò file chữ để dịch.",
                                            ra.display()
                                        ))
                                    });
                                }
                            }
                        }
                    });
                } else if ui.button("Thử đọc lại").clicked() {
                    self.eng_mo_lai = true;
                }
            }
            return;
        };
        self.dung = x.viec().dung.clone();
        *self.dung_g.lock().unwrap() = self.dung.clone();
        let so_bo_nho = x.viec().bo_nho.lock().map(|b| b.len()).unwrap_or(0);
        if !ban && self.eng_tk.map(|t| t.0) != Some(so_bo_nho) {
            let tk = x.thong_ke();
            self.eng_tk = Some((so_bo_nho, tk, x.viec().uoc_tinh_usd(tk.3), x.da_cai()));
        }
        let Some((_, (tong, da, con, ky), usd, da_cai)) = self.eng_tk else {
            return;
        };
        let ten = x.ten();
        let la_renpy = matches!(x, GameEngine::Rp(_));
        let la_unreal = matches!(x, GameEngine::Ue(_));
        let goc_ue = match x {
            GameEngine::Ue(u) => Some(u.goc.clone()),
            _ => None,
        };
        let la_godot = matches!(x, GameEngine::Gd(_));
        let mut lam: Option<&str> = None;
        the(ui, &format!("VIỆT HÓA {}", ten.to_uppercase()), |ui| {
            ui.label(format!(
                "{tong} câu cần dịch • đã dịch {da} • còn {con} câu ({ky} ký tự)"
            ));
            if let GameEngine::Gd(gd) = x {
                ui.label(
                    RichText::new(format!(
                        "Godot {}.{}.{} • {} (PCK v{}) • {} file chữ đọc được",
                        gd.godot[0],
                        gd.godot[1],
                        gd.godot[2],
                        gd.ten_pck,
                        gd.phien_ban_pck,
                        gd.so_tep()
                    ))
                    .small()
                    .weak(),
                );
            }
            if let GameEngine::Ue(u) = x {
                ui.label(
                    RichText::new(format!(
                        "Unreal Engine • pak bản {} • {} file pak • {} file .locres tiếng Anh • {} font .ufont{}",
                        u.phien_ban_pak,
                        u.so_pak,
                        u.so_locres(),
                        u.so_ufont(),
                        if u.pak_loi.is_empty() {
                            String::new()
                        } else {
                            format!(" • {} pak không đọc được (mã hóa/Oodle...)", u.pak_loi.len())
                        }
                    ))
                    .small()
                    .weak(),
                );
            }
            if let GameEngine::Rp(r) = x {
                ui.label(
                    RichText::new(format!(
                        "Ren'Py {} • {} câu thoại • {} chuỗi menu / giao diện",
                        r.trich.phien_ban,
                        r.trich.khoi.len(),
                        r.trich.chuoi.len()
                    ))
                    .small()
                    .weak(),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Dịch offline (miễn phí)",
                    "Đang dịch",
                    crate::kieu::TIM,
                    !ban && con > 0 && dich::offline::co_the_dung(),
                ) {
                    lam = Some("offline");
                }
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    &format!("Dịch bằng Claude (~{usd:.2} USD)"),
                    "Đang dịch",
                    crate::kieu::TIM,
                    !ban && con > 0 && dich::claude::co_khoa(),
                ) {
                    lam = Some("claude");
                }
                if dich::openai::co_cau_hinh()
                    && crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        &dich::openai::nhan_nut(),
                        "Đang dịch",
                        crate::kieu::TIM,
                        !ban && con > 0,
                    )
                {
                    lam = Some("openai");
                }
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "AI local sửa câu dịch dở",
                    "Đang soát",
                    crate::kieu::TIM,
                    !ban && da > 0,
                ) {
                    lam = Some("ai_sua");
                }
                ui.label("Giới hạn mỗi lần:");
                for g in [1.0, 2.0, 5.0] {
                    ui.selectable_value(&mut self.gioi_han, g, format!("{g:.0} USD"));
                }
            });
            if la_renpy
                && ui
                    .add_enabled(!ban, egui::Button::new("Đọc lại chữ từ game"))
                    .on_hover_text("Chạy lại engine Ren'Py của game (khi game cập nhật bản mới)")
                    .clicked()
            {
                self.eng_mo_lai = true;
            }
            ui.label(RichText::new("Giữ nguyên tên riêng và mã điều khiển. Câu đã dịch được lưu lại, lần sau chỉ dịch câu mới.").small().weak());
        });
        the(ui, "CÀI VÀO GAME", |ui| {
            ui.label(if da_cai {
                RichText::new("Đang cài trong game: CÓ bản Việt hóa").color(Color32::LIGHT_GREEN)
            } else {
                RichText::new("Đang cài trong game: chưa")
            });
            if !la_godot {
                ui.checkbox(&mut self.eng_font, if la_unreal { "Thay font .ufont bằng Be Vietnam Pro (bật nếu game lỗi dấu tiếng Việt)" } else { "Kèm font tiếng Việt (Be Vietnam Pro)" });
            }
            ui.horizontal_wrapped(|ui| {
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    if da_cai {
                        "Cài lại (cập nhật câu mới dịch)"
                    } else {
                        "Cài Việt hóa"
                    },
                    "Đang cài",
                    crate::kieu::TIM,
                    !ban && da > 0,
                ) {
                    lam = Some("cai");
                }
                if da_cai {
                    if self.hoi_go {
                        ui.label(
                            RichText::new("Gỡ Việt hóa, game trở lại tiếng Anh?")
                                .color(Color32::YELLOW),
                        );
                        if ui.button("Đồng ý").clicked() {
                            lam = Some("go");
                            self.hoi_go = false;
                        }
                        if ui.button("Thôi").clicked() {
                            self.hoi_go = false;
                        }
                    } else if ui
                        .add_enabled(!ban, egui::Button::new("Gỡ Việt hóa"))
                        .clicked()
                    {
                        self.hoi_go = true;
                    }
                }
                if ui
                    .add_enabled(!ban && da > 0, egui::Button::new("Kiểm tra lỗi dịch (QA)"))
                    .on_hover_text("Quét tự động lỗi lệch biến {0}/%s, lệch thẻ <color>/<b>, câu chưa dịch, câu quá dài trước khi cài")
                    .clicked()
                {
                    lam = Some("qa");
                }
                if let Some(ref goc) = goc_ue {
                    let co_ue4ss = crate::viet_hoa::ue4ss::da_cai(goc);
                    if co_ue4ss {
                        if ui
                            .add_enabled(!ban, egui::Button::new("Gỡ UE4SS"))
                            .on_hover_text("Gỡ UE4SS khỏi Binaries\\Win64 của game")
                            .clicked()
                        {
                            lam = Some("go_ue4ss");
                        }
                    } else if ui
                        .add_enabled(
                            !ban,
                            egui::Button::new("Cài UE4SS (mở khóa mod UE4/UE5)")
                                .fill(crate::kieu::XANH_BIEN),
                        )
                        .on_hover_text("Tải & cài RE-UE4SS vào Binaries\\Win64 để game UE4/UE5 nhận file pakchunk99-viethoa_P.pak")
                        .clicked()
                    {
                        lam = Some("cai_ue4ss");
                    }
                }
            });
            let cach = if la_unreal {
                "Đóng gói mod pakchunk99-viethoa_P.pak vào thư mục Paks của game (chứa Game.locres đã dịch, ghi đè đúng đường dẫn gốc; kèm font Be Vietnam Pro cho .ufont nếu tick). Không sửa file gốc. Gỡ = xóa file mod đó. Game phải đang để ngôn ngữ tiếng Anh."
            } else if la_godot {
                "Vá chữ đã dịch trực tiếp vào file .pck; bản gốc được sao lưu ở thư mục _viet_hoa_goc trong game. Gỡ = trả lại file .pck gốc."
            } else if la_renpy {
                "Ghi bản dịch vào game\\tl\\viethoa (cách dịch chuẩn của Ren'Py) + file bật tiếng Việt game\\zz_viet_hoa.rpy. Không sửa file gốc. Gỡ = xóa các file đó."
            } else {
                "Ghi chữ đã dịch vào data\\*.json; bản gốc sao lưu ở thư mục _viet_hoa_goc trong game. Lời thoại dài được ngắt dòng lại (khung thoại tự sang trang). Gỡ = trả lại bản gốc."
            };
            ui.label(
                RichText::new(format!("{cach}\nTẮT GAME trước khi cài / gỡ."))
                    .small()
                    .weak(),
            );
        });
        drop(g);

        let gioi_han = self.gioi_han;
        let font = self.eng_font;
        match lam {
            Some("ai_sua") => self.chay_eng("AI local đang soát bản dịch", |x, bc| {
                let cap = x.viec().cau_nghi_van(400);
                let n = x.viec_mut().ai_sua(cap, bc).map_err(|e| e.to_string())?;
                Ok(format!("AI đã sửa {n} câu dịch dở. Bấm lại để soát tiếp, rồi Cài Việt hóa."))
            }),
            Some("offline") => self.chay_eng("Đang dịch offline", |x, bc| {
                let ds = x.cau_can_dich();
                let ok = x.viec_mut().chay_offline(ds, bc).map_err(|e| e.to_string())?;
                Ok(if ok {
                    "Dịch offline xong. Bấm Cài Việt hóa (tắt game trước).".into()
                } else {
                    format!("Chưa dịch hết: còn {} câu (danh sách ở cau_chua_dich.txt trong thư mục dữ liệu game). Bấm dịch lần nữa để thử tiếp.", x.viec().loi)
                })
            }),
            Some("claude") => self.chay_eng("Đang dịch bằng Claude", move |x, bc| {
                let ds = x.cau_can_dich();
                let v = x.viec_mut();
                let ok = v.chay_claude(ds, gioi_han, bc).map_err(|e| e.to_string())?;
                Ok(format!(
                    "{} • tốn {:.3} USD",
                    if ok {
                        "Dịch bằng Claude xong"
                    } else {
                        "Chưa dịch hết (bị dừng, chạm giới hạn USD hoặc còn câu hỏng, xem nhật ký) – bấm lại để dịch tiếp"
                    },
                    v.tien
                ))
            }),
            Some("openai") => self.chay_eng("Đang dịch bằng API OpenAI", move |x, bc| {
                let ds = x.cau_can_dich();
                let v = x.viec_mut();
                let ok = v.chay_openai(ds, bc).map_err(|e| e.to_string())?;
                Ok(if ok {
                    "Dịch bằng API xong. Bấm Cài Việt hóa (tắt game trước).".into()
                } else {
                    format!(
                        "Chưa dịch hết: còn {} câu (bị dừng hoặc còn câu hỏng, xem nhật ký) – bấm lại để dịch tiếp",
                        v.loi
                    )
                })
            }),
            Some("cai") => {
                self.eng_tk = None;
                self.chay_eng("Đang cài vào game (tắt game trước)", move |x, bc| {
                    let _thuc = duong_dan::GiuMayThuc::moi();
                    let kq = x.cai(font, &|s| bc.bao(s)).map_err(|e| format!("{e:#}"))?;
                    Ok(format!("{kq} Mở game để chơi."))
                });
            }
            Some("go") => {
                self.eng_tk = None;
                self.chay_eng("Đang gỡ Việt hóa", |x, _| {
                    let n = x.go().map_err(|e| format!("{e:#}"))?;
                    Ok(format!(
                        "Đã gỡ Việt hóa ({n} file trả lại bản gốc) – game trở lại tiếng Anh."
                    ))
                });
            }
            Some("qa") => self.chay_eng("Đang kiểm tra chất lượng bản dịch (QA)", |x, _| {
                let bn = x
                    .viec()
                    .bo_nho
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let bc = viet_hoa_core::kiem_tra_dich::kiem_tra(
                    bn.iter().map(|(k, v)| (k.as_str(), v.as_str())),
                );
                Ok(bc.tom_tat())
            }),
            Some("cai_ue4ss") => {
                if let Some(goc2) = goc_ue {
                    let tt = self.tt.clone();
                    let o_tam = Arc::new(Mutex::new(()));
                    chay_nen(&tt, o_tam, "Đang cài RE-UE4SS (mở khóa mod UE4/UE5)", move |_, bc| {
                        let bin = crate::viet_hoa::ue4ss::cai(&goc2, &|s| bc.bao(s))
                            .map_err(|e| format!("{e:#}"))?;
                        Ok(format!(
                            "Đã cài RE-UE4SS vào {}. Mở lại game để kích hoạt mod pakchunk99-viethoa_P.pak!",
                            bin.display()
                        ))
                    });
                }
            }
            Some("go_ue4ss") => {
                if let Some(goc2) = goc_ue {
                    let tt = self.tt.clone();
                    let o_tam = Arc::new(Mutex::new(()));
                    chay_nen(&tt, o_tam, "Đang gỡ RE-UE4SS", move |_, _| {
                        let n = crate::viet_hoa::ue4ss::go(&goc2).map_err(|e| format!("{e:#}"))?;
                        Ok(format!("Đã gỡ RE-UE4SS ({n} mục đã xóa khỏi Binaries\\Win64)."))
                    });
                }
            }
            _ => {}
        }
    }
}
