//! Trang "Việt hóa game": thư viện game + Dò file chữ (giống app cũ, gọn hơn).

mod engine;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use crate::viet_hoa::crimson_desert::{self as vcd, CrimsonDesert};
use crate::viet_hoa::do_file::{self, ViecFile};
use crate::viet_hoa::rdr2::Rdr2Game;
use crate::viet_hoa::tim_game::{self, Game, LoaiGame};
use crate::viet_hoa::tomb_raider::{LoaiTr, TombRaider};
use crate::viet_hoa::viec_dich::BaoCao;
use crate::{dich, duong_dan};

/// Tình hình việc nền (dò, dịch, ghi...).
#[derive(Default)]
struct TienTrinh {
    viec: Option<String>,
    thong_bao: String,
    xong: usize,
    tong: usize,
    usd: f64,
}

struct BaoTt(Arc<Mutex<TienTrinh>>);

impl BaoCao for BaoTt {
    fn bao(&self, s: &str) {
        self.0.lock().unwrap().thong_bao = s.to_string();
    }
    fn tien_do(&self, xong: usize, tong: usize, usd: f64) {
        let mut t = self.0.lock().unwrap();
        t.xong = xong;
        t.tong = tong;
        t.usd = usd;
    }
}

pub struct TrangVietHoa {
    games: Option<Vec<Game>>,
    dang_tim: Arc<Mutex<Option<Vec<Game>>>>,
    chon: Option<usize>,
    viec: Option<Arc<Mutex<ViecFile>>>,
    tt: Arc<Mutex<TienTrinh>>,
    dung: Arc<AtomicBool>,
    gioi_han: f64,
    khong_dau: bool,
    hoi_tra_lai: bool,
    /// Crimson Desert (công cụ riêng): đọc nền, None khi chưa đọc xong
    cd: Option<Arc<Mutex<Option<CrimsonDesert>>>>,
    cd_tab: u8,
    cd_ruong_m: u32,
    cd_mod_ra: Option<PathBuf>,
    cd_tim_nv: String,
    cd_pb_cache: Option<(PathBuf, Vec<(String, String)>, Vec<String>)>,
    cd_mo_gan_giong: bool,
    cd_chi_boss: bool,
    cd_tk: Option<(usize, (usize, usize, usize, usize), f64)>,
    /// Tomb Raider (Rise / 2013 / Shadow)
    tr: Option<Arc<Mutex<Option<TombRaider>>>>,
    /// Red Dead Redemption 2 (RAGE / LML)
    rdr2: Option<Arc<Mutex<Option<Rdr2Game>>>>,
    /// thống kê đã tính: (số câu bộ nhớ, (dòng, tổng, đã, còn, ký tự), (phụ đề, đã dịch, đã lồng), USD, đã cài)
    tr_tk: Option<(usize, TkTr)>,
    hoi_go: bool,
    /// Crimson Desert: chọn gói nào khi "Xuất gói ra thư mục..."
    xuat_chu: bool,
    xuat_long: bool,
    /// cờ dừng hiện tại (cho thanh tiến trình toàn cục)
    dung_g: Arc<Mutex<Arc<AtomicBool>>>,
    /// RPG Maker MV/MZ, Ren'Py, Unreal (.pak)
    eng: Option<Arc<Mutex<Option<engine::GameEngine>>>>,
    eng_tk: Option<engine::TkEng>,
    eng_font: bool,
    eng_mo_lai: bool,
    eng_aes: String,
    /// loại engine đã dò của từng thư mục game (tránh dò ổ đĩa mỗi khung hình)
    eng_loai: std::collections::HashMap<PathBuf, Option<&'static str>>,
    /// dB thêm cho tiếng lồng game (Tomb Raider, Crimson Desert)
    am_db: f64,
}

type TkTr = (
    (usize, usize, usize, usize, usize),
    (usize, usize, usize),
    f64,
    bool,
);

fn loai_tr(l: LoaiGame) -> Option<LoaiTr> {
    match l {
        LoaiGame::Rise => Some(LoaiTr::Rise),
        LoaiGame::Tr2013 => Some(LoaiTr::Tr2013),
        LoaiGame::Shadow => Some(LoaiTr::Shadow),
        _ => None,
    }
}

/// Chạy việc nền trên đối tượng dùng chung; tự cập nhật tiến trình.
fn chay_nen<T: Send + 'static>(
    tt: &Arc<Mutex<TienTrinh>>,
    doi_tuong: Arc<Mutex<T>>,
    ten: &str,
    viec: impl FnOnce(&mut T, &BaoTt) -> Result<String, String> + Send + 'static,
) {
    {
        let mut t = tt.lock().unwrap();
        if t.viec.is_some() {
            return;
        }
        *t = TienTrinh {
            viec: Some(ten.to_string()),
            thong_bao: format!("{ten}..."),
            ..Default::default()
        };
    }
    let tt = tt.clone();
    std::thread::spawn(move || {
        let bc = BaoTt(tt.clone());
        let kq = {
            let mut g = doi_tuong.lock().unwrap_or_else(|e| e.into_inner());
            viec(&mut g, &bc)
        };
        let mut t = tt.lock().unwrap();
        t.viec = None;
        t.thong_bao = match kq {
            Ok(s) => s,
            Err(e) => format!("Lỗi: {e}"),
        };
        duong_dan::nhat_ky(&format!("Việt hóa game: {}", t.thong_bao));
    });
}

impl Default for TrangVietHoa {
    fn default() -> Self {
        Self {
            games: None,
            dang_tim: Arc::new(Mutex::new(None)),
            chon: None,
            viec: None,
            tt: Arc::new(Mutex::new(TienTrinh::default())),
            dung: Arc::new(AtomicBool::new(false)),
            gioi_han: 1.0,
            khong_dau: false,
            hoi_tra_lai: false,
            cd: None,
            cd_tab: 0,
            cd_ruong_m: 200,
            cd_mod_ra: None,
            cd_tim_nv: String::new(),
            cd_pb_cache: None,
            cd_mo_gan_giong: false,
            cd_chi_boss: false,
            cd_tk: None,
            tr: None,
            rdr2: None,
            tr_tk: None,
            hoi_go: false,
            xuat_chu: true,
            xuat_long: true,
            dung_g: Arc::new(Mutex::new(Arc::new(AtomicBool::new(false)))),
            eng: None,
            eng_tk: None,
            eng_font: true,
            eng_mo_lai: false,
            eng_aes: String::new(),
            eng_loai: Default::default(),
            am_db: crate::am_luong::doc(crate::am_luong::Loai::Game),
        }
    }
}

/// Gói lồng tiếng Crimson Desert mà nút Lồng A / B ghi ra Desktop.
const GOI_LONG_TIENG: [&str; 2] = ["LongTieng_NhanVat.zip", "LongTieng_DanThuong.zip"];

/// Xuất gói Việt hóa chữ (ghi mới) và / hoặc chép gói lồng tiếng đã có vào thư mục `dich`.
fn xuat_ra_thu_muc(
    cd: &CrimsonDesert,
    dich: &std::path::Path,
    chu: bool,
    long: bool,
    bc: &BaoTt,
) -> Result<String, String> {
    let mut da: Vec<String> = Vec::new();
    let mut thieu: Vec<String> = Vec::new();
    if chu {
        bc.bao("Đang ghi gói Việt hóa chữ");
        let p = dich.join(vcd::TEN_GOI);
        let n = cd.xuat_goi(&p).map_err(|e| e.to_string())?;
        if n > 0 {
            da.push(format!("{} ({n} câu)", vcd::TEN_GOI));
        } else {
            let _ = std::fs::remove_file(&p);
            thieu.push("Việt hóa chữ (chưa dịch câu nào)".into());
        }
    }
    if long {
        let desk = duong_dan::desktop();
        let cung_cho = std::fs::canonicalize(&desk).ok() == std::fs::canonicalize(dich).ok();
        for t in GOI_LONG_TIENG {
            let nguon = desk.join(t);
            if !nguon.is_file() {
                thieu.push(format!("{t} (chưa lồng xong)"));
                continue;
            }
            if !cung_cho {
                bc.bao(&format!("Đang chép {t}"));
                let ra = dich.join(t);
                let tam = ra.with_extension("zip.tam");
                std::fs::copy(&nguon, &tam).map_err(|e| format!("chép {t}: {e}"))?;
                std::fs::rename(&tam, &ra).map_err(|e| format!("ghi {t}: {e}"))?;
            }
            da.push(t.to_string());
        }
    }
    if da.is_empty() {
        return Err(format!("chưa có gói nào để xuất: {}", thieu.join(", ")));
    }
    duong_dan::mo_explorer(dich);
    let mut kq = format!("Đã xuất vào {}: {}", dich.display(), da.join(", "));
    if !thieu.is_empty() {
        kq += &format!(". Chưa có: {}", thieu.join(", "));
    }
    Ok(kq)
}

fn the(ui: &mut egui::Ui, tieu_de: &str, noi: impl FnOnce(&mut egui::Ui)) {
    crate::kieu::khoi(ui, tieu_de, noi);
}

impl TrangVietHoa {
    fn tim_lai(&mut self) {
        self.games = None;
        let o = self.dang_tim.clone();
        std::thread::spawn(move || {
            *o.lock().unwrap() = Some(tim_game::tim_tat_ca());
        });
    }

    pub fn dang_ky_tt(&self) {
        let t = self.tt.clone();
        crate::tien_trinh::dang_ky("viet_hoa", Some(self.dung_g.clone()), move || {
            let g = t.lock().unwrap();
            crate::tien_trinh::Anh {
                dang_ban: g.viec.is_some(),
                ten: g.viec.clone().unwrap_or_else(|| "Việt hóa game".into()),
                thong_bao: g.thong_bao.clone(),
                tien: (g.tong > 0).then(|| g.xong as f32 / g.tong as f32),
                loi: g.thong_bao.starts_with("Lỗi"),
            }
        });
    }

    fn dang_ban(&self) -> bool {
        self.tt.lock().unwrap().viec.is_some()
    }

    /// Chạy việc nền với ViecFile; tự cập nhật tiến trình.
    fn chay(
        &self,
        ten: &str,
        viec: impl FnOnce(&mut ViecFile, &BaoTt) -> Result<String, String> + Send + 'static,
    ) {
        let Some(v) = self.viec.clone() else { return };
        chay_nen(&self.tt, v, ten, viec);
    }

    /// Chạy việc nền với Crimson Desert đã đọc xong.
    fn chay_cd(
        &self,
        ten: &str,
        viec: impl FnOnce(&mut CrimsonDesert, &BaoTt) -> Result<String, String> + Send + 'static,
    ) {
        let Some(o) = self.cd.clone() else { return };
        chay_nen(&self.tt, o, ten, move |cd, bc| match cd.as_mut() {
            Some(cd) => viec(cd, bc),
            None => Err("chưa đọc xong chữ của game".into()),
        });
    }

    fn mo_cd(&mut self, i: usize) {
        let thu_muc = self.games.as_ref().unwrap()[i].thu_muc.clone();
        self.chon = Some(i);
        self.viec = None;
        self.cd_tab = 0;
        self.cd_tk = None;
        *self.tt.lock().unwrap() = TienTrinh::default();
        let o = Arc::new(Mutex::new(None));
        self.cd = Some(o.clone());
        chay_nen(
            &self.tt,
            o,
            "Đang đọc chữ tiếng Anh của game",
            move |cd, _| {
                let v = CrimsonDesert::nap(&thu_muc).map_err(|e| e.to_string())?;
                *cd = Some(v);
                Ok(String::new())
            },
        );
    }

    fn chay_tr(
        &self,
        ten: &str,
        viec: impl FnOnce(&mut TombRaider, &BaoTt) -> Result<String, String> + Send + 'static,
    ) {
        let Some(o) = self.tr.clone() else { return };
        chay_nen(&self.tt, o, ten, move |x, bc| match x.as_mut() {
            Some(x) => viec(x, bc),
            None => Err("chưa đọc xong chữ của game".into()),
        });
    }

    fn mo_tr(&mut self, i: usize) {
        let g = &self.games.as_ref().unwrap()[i];
        let (thu_muc, Some(loai)) = (g.thu_muc.clone(), loai_tr(g.loai())) else {
            return;
        };
        self.chon = Some(i);
        self.viec = None;
        self.tr_tk = None;
        self.hoi_go = false;
        *self.tt.lock().unwrap() = TienTrinh::default();
        let o = Arc::new(Mutex::new(None));
        self.tr = Some(o.clone());
        let dung = Arc::new(AtomicBool::new(false));
        self.dung = dung.clone();
        *self.dung_g.lock().unwrap() = self.dung.clone();
        chay_nen(
            &self.tt,
            o,
            "Đang đọc chữ của game (lần đầu đọc phụ đề phim mất 1–3 phút)",
            move |x, bc| {
                let v = TombRaider::nap(&thu_muc, loai, &|s| bc.bao(s), &dung)
                    .map_err(|e| e.to_string())?;
                *x = Some(v);
                Ok(String::new())
            },
        );
    }

    fn ve_tr(&mut self, ui: &mut egui::Ui) {
        let Some(o) = self.tr.clone() else { return };
        let ban = self.dang_ban();
        let Ok(g) = o.try_lock() else {
            ui.label(RichText::new("Tomb Raider: đang làm việc nền...").weak());
            return;
        };
        let Some(x) = g.as_ref() else {
            if !ban {
                ui.label(
                    RichText::new("Chưa đọc được chữ của game (xem lỗi ở trên).")
                        .color(Color32::LIGHT_RED),
                );
            }
            return;
        };
        self.dung = x.viec.dung.clone();
        *self.dung_g.lock().unwrap() = self.dung.clone();
        let so_bo_nho = x.viec.bo_nho.lock().map(|b| b.len()).unwrap_or(0);
        if !ban && self.tr_tk.as_ref().map(|t| t.0) != Some(so_bo_nho) {
            let tk = x.thong_ke();
            self.tr_tk = Some((
                so_bo_nho,
                (
                    tk,
                    x.thong_ke_phu_de(),
                    x.viec.uoc_tinh_usd(tk.4),
                    x.da_cai(),
                ),
            ));
        }
        let Some((_, ((dong, tong, da, con, ky), (pd, pd_da, long), usd, da_cai))) = self.tr_tk
        else {
            return;
        };
        let loai = x.loai;
        let mut lam: Option<&str> = None;
        the(
            ui,
            &format!("VIỆT HÓA {}", loai.ten().to_uppercase()),
            |ui| {
                if x.co_viet_hoa_san {
                    ui.label(RichText::new("Game đã có sẵn bản Việt hóa chữ (của nhóm khác) – không cần dịch / cài chữ.").color(Color32::LIGHT_GREEN));
                }
                ui.label(format!("{dong} dòng chữ • {tong} câu cần dịch • đã dịch {da} • còn {con} câu ({ky} ký tự)"));
                if loai != LoaiTr::Shadow {
                    ui.label(format!("Phụ đề phim / lời thoại: {pd} câu, đã dịch {pd_da} (gộp trong bước Dịch) • {long} đoạn đã lồng tiếng"));
                }
                if let Some(e) = &x.loi_phu_de {
                    ui.label(
                        RichText::new(format!("Không đọc được phụ đề phim: {e}"))
                            .color(Color32::YELLOW),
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
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "AI local sửa câu dịch dở",
                        "Đang soát",
                        crate::kieu::TIM,
                        !ban,
                    ) {
                        lam = Some("ai_sua");
                    }
                    ui.label("Giới hạn mỗi lần:");
                    for g in [1.0, 2.0, 5.0] {
                        ui.selectable_value(&mut self.gioi_han, g, format!("{g:.0} USD"));
                    }
                });
                ui.label(RichText::new("Giữ nguyên tiếng Anh: tên người, địa danh, tổ chức. Câu đã dịch được lưu lại, lần sau chỉ dịch câu mới.").small().weak());
            },
        );
        the(ui, "CÀI VÀO GAME", |ui| {
            ui.label(if da_cai {
                RichText::new("Đang cài trong game: CÓ bản Việt hóa").color(Color32::LIGHT_GREEN)
            } else {
                RichText::new("Đang cài trong game: chưa")
            });
            ui.horizontal_wrapped(|ui| {
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Cài Việt hóa (có dấu)",
                    "Đang cài",
                    crate::kieu::TIM,
                    !ban && da > 0,
                ) {
                    lam = Some("cai");
                }
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Cài (không dấu)",
                    "Đang cài",
                    crate::kieu::TIM,
                    !ban && da > 0,
                ) {
                    lam = Some("cai_kd");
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
            });
            let cach = match loai {
                LoaiTr::Rise => "Tạo gói mod riêng trong thư mục game (chữ, phụ đề phim, lời thoại, giọng đã lồng, font tiếng Việt) – không sửa file gốc. Gỡ = xóa gói.",
                LoaiTr::Tr2013 => "Tạo lại gói patch2.000.tiger (bản gốc giữ ở bigfile._orig.patch2.000.tiger). Gỡ = trả lại bản gốc.",
                LoaiTr::Shadow => "Tạo gói mod riêng trong thư mục game – không sửa file gốc. Gỡ = xóa gói.",
            };
            ui.label(RichText::new(format!("{cach}\nTẮT GAME trước khi cài / gỡ. Trong game để ngôn ngữ English. Font game thiếu dấu > dùng \"không dấu\".")).small().weak());
        });
        let mut am_db = self.am_db;
        let tt_am = self.tt.clone();
        let wav_tr = x.thu_muc_wav();
        if loai != LoaiTr::Shadow {
            the(ui, "LỒNG TIẾNG VIỆT (VieNeu)", |ui| {
                let co = crate::viet_hoa::giong_vieneu::tim_vieneu().is_some();
                ui.label(format!("{long} đoạn đã lồng tiếng. Giọng đã lồng bằng app cũ vẫn dùng được và được cài kèm."));
                if !co {
                    ui.label(
                        RichText::new(
                            "Không thấy app VieNeu – mở VieNeu, cài bản GPU rồi quay lại.",
                        )
                        .color(Color32::YELLOW),
                    );
                }
                if let Some(tb) =
                    crate::am_luong::ve(ui, crate::am_luong::Loai::Game, &mut am_db, 4.0, &[wav_tr])
                {
                    tt_am.lock().unwrap().thong_bao = tb;
                }
                ui.horizontal_wrapped(|ui| {
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "Lồng thử ~16 đoạn đầu game",
                        "Đang lồng",
                        crate::kieu::CAM,
                        !ban && co && pd_da > 0,
                    ) {
                        lam = Some("long_thu");
                    }
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "Lồng tiếng toàn bộ",
                        "Đang lồng",
                        crate::kieu::CAM,
                        !ban && co && pd_da > 0,
                    ) {
                        lam = Some("long");
                    }
                });
                ui.label(RichText::new("Cần dịch chữ trước. Tắt game, đóng app VieNeu, laptop thì cắm sạc. Chạy lại = làm tiếp phần còn thiếu. Lồng xong bấm Cài Việt hóa để ghi giọng vào game.").small().weak());
            });
        }
        self.am_db = am_db;
        drop(g);

        let gioi_han = self.gioi_han;
        match lam {
            Some("ai_sua") => self.chay_tr("AI local đang soát bản dịch", |x, bc| {
                let cap = x.viec.cau_nghi_van(400);
                let n = x.viec.ai_sua(cap, bc).map_err(|e| e.to_string())?;
                Ok(format!("AI đã sửa {n} câu dịch dở. Bấm lại để soát tiếp phần còn lại, rồi Cài Việt hóa."))
            }),
            Some("offline") => self.chay_tr("Đang dịch offline", |x, bc| {
                let ds = x.cau_can_dich();
                let ok = x.viec.chay_offline(ds, bc).map_err(|e| e.to_string())?;
                Ok(if ok {
                    "Dịch offline xong. Bấm Cài Việt hóa (tắt game trước).".into()
                } else {
                    format!("Chưa dịch hết: còn {} câu (đã thử lại, danh sách ở cau_chua_dich.txt trong thư mục dữ liệu game). Bấm dịch lần nữa để thử tiếp.", x.viec.loi)
                })
            }),
            Some("claude") => self.chay_tr("Đang dịch bằng Claude", move |x, bc| {
                let ds = x.cau_can_dich();
                let ok = x
                    .viec
                    .chay_claude(ds, gioi_han, bc)
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "{} • tốn {:.3} USD",
                    if ok {
                        "Dịch bằng Claude xong"
                    } else {
                        "Chưa dịch hết (bị dừng, chạm giới hạn USD hoặc còn câu hỏng, xem nhật ký) – bấm lại để dịch tiếp"
                    },
                    x.viec.tien
                ))
            }),
            Some(k @ ("cai" | "cai_kd")) => {
                let kd = k == "cai_kd";
                self.tr_tk = None;
                self.chay_tr(
                    "Đang cài vào game (tắt game trước)",
                    move |x, bc| {
                        let _thuc = duong_dan::GiuMayThuc::moi();
                        let dung = x.viec.dung.clone();
                        dung.store(false, Ordering::SeqCst);
                        x.cai(kd, &|s| bc.bao(s), &dung)
                            .map_err(|e| e.to_string())?;
                        Ok(format!("{} Mở game để chơi.", x.ket_qua_cai))
                    },
                );
            }
            Some(k @ ("long_thu" | "long")) => {
                let thu = k == "long_thu";
                self.tr_tk = None;
                self.chay_tr(
                    if thu { "Đang lồng thử" } else { "Đang lồng tiếng" },
                    move |x, bc| {
                        let _thuc = duong_dan::GiuMayThuc::moi();
                        let _ai = crate::ai_local::KhoaLongTieng::vao().map_err(|e| e.to_string())?;
                        let dung = x.viec.dung.clone();
                        dung.store(false, Ordering::SeqCst);
                        let kq = x
                            .long_tieng(
                                thu,
                                4.0 + am_db,
                                &dung,
                                &|s| bc.bao(s),
                                &|a, b, s| {
                                    bc.tien_do(a, b, 0.0);
                                    bc.bao(&format!("{s} ({a}/{b})"));
                                },
                            )
                            .map_err(|e| e.to_string())?;
                        Ok(match kq {
                            None => "Đã dừng – bấm lại để làm tiếp.".to_string(),
                            Some(k) => format!(
                                "Lồng xong {} file mới • tổng {}/{} file đã có giọng Việt. Bấm Cài Việt hóa để ghi vào game.",
                                k.file, k.da_co, k.tong
                            ),
                        })
                    },
                );
            }
            Some("go") => {
                self.tr_tk = None;
                self.chay_tr("Đang gỡ Việt hóa", |x, _| {
                    x.go().map_err(|e| e.to_string())?;
                    Ok("Đã gỡ Việt hóa – game trở lại tiếng Anh.".into())
                });
            }
            _ => {}
        }
    }

    fn mo_rdr2(&mut self, i: usize) {
        let g = &self.games.as_ref().unwrap()[i];
        let thu_muc = g.thu_muc.clone();
        self.chon = Some(i);
        self.viec = None;
        self.hoi_go = false;
        *self.tt.lock().unwrap() = TienTrinh::default();
        let o = Arc::new(Mutex::new(None));
        self.rdr2 = Some(o.clone());
        let dung = Arc::new(AtomicBool::new(false));
        self.dung = dung.clone();
        *self.dung_g.lock().unwrap() = self.dung.clone();
        chay_nen(
            &self.tt,
            o,
            "Đang kiểm tra thư mục Red Dead Redemption 2",
            move |x, _| {
                let v = Rdr2Game::nap(&thu_muc).map_err(|e| e.to_string())?;
                *x = Some(v);
                Ok(String::new())
            },
        );
    }

    fn ve_rdr2(&mut self, ui: &mut egui::Ui) {
        let Some(o) = self.rdr2.clone() else { return };
        let ban = self.dang_ban();
        let Ok(mut g) = o.try_lock() else {
            ui.label(RichText::new("Red Dead Redemption 2: đang làm việc nền...").weak());
            return;
        };
        let Some(x) = g.as_mut() else {
            if !ban {
                ui.label(
                    RichText::new("Chưa đọc được thư mục Red Dead Redemption 2 (xem lỗi ở trên).")
                        .color(Color32::LIGHT_RED),
                );
            }
            return;
        };
        self.dung = x.viec.dung.clone();
        *self.dung_g.lock().unwrap() = self.dung.clone();

        let kt = x.kiem_tra.clone();
        let da_cai = x.da_cai();
        let theo_muc = x.thong_ke_theo_muc();
        let (tong, da, con, ky) = x.thong_ke();
        let usd = x.viec.uoc_tinh_usd(ky);
        let thu_muc_game = x.thu_muc.clone();
        let co_openrage = crate::viet_hoa::rdr2::co_openrage();
        let so_font = crate::viet_hoa::rdr2::so_file_font_san();
        let so_awc = x.awc_list.len();
        let co_vieneu = crate::viet_hoa::giong_vieneu::tim_vieneu().is_some();
        let mut hanh_dong: Option<&str> = None;
        let mut tep_nhap: Option<PathBuf> = None;
        let mut thu_muc_nhap: Option<PathBuf> = None;
        let mut tep_csv_xuat: Option<PathBuf> = None;
        let mut tep_csv_nap: Option<PathBuf> = None;
        let mut tep_lml_zip: Option<PathBuf> = None;
        let mut tep_khoa_rdr2: Option<PathBuf> = None;
        let mut tep_awc_csv_xuat: Option<PathBuf> = None;
        let mut tep_awc_long: Option<(PathBuf, PathBuf)> = None;

        the(ui, "RED DEAD REDEMPTION 2 – RAGE ENGINE & LML", |ui| {
            ui.add(
                egui::Label::new(format!(
                    "RDR2.exe: {} • Gói .rpf: {} file ({} MB) • Oodle DLL: {} • OpenRAGE CLI: {}",
                    if kt.co_rdr2_exe { "có" } else { "chưa thấy" },
                    kt.so_file_rpf,
                    kt.tong_bytes_rpf >> 20,
                    if kt.co_oodle_dll { "có" } else { "chưa thấy" },
                    if co_openrage {
                        "sẵn sàng"
                    } else {
                        "chưa tải (tự tải khi trích xuất)"
                    }
                ))
                .wrap(),
            );
            ui.add(
                egui::Label::new(format!(
                    "Lenny's Mod Loader (vfs.asi): {} • ASI Loader (dinput8/version.dll): {} • Font Việt (.gfx/.ytd): {} • Đã cài VietHoa: {}",
                    if kt.co_lml_vfs { "đã có" } else { "chưa có" },
                    if kt.co_asi_loader { "đã có" } else { "chưa có" },
                    if so_font > 0 {
                        format!("{so_font} file")
                    } else {
                        "chưa có (nên dùng Cài không dấu)".into()
                    },
                    if da_cai { "có" } else { "chưa" }
                ))
                .wrap(),
            );
            ui.add(
                egui::Label::new(
                    RichText::new("Lưu ý: Chỉ dùng bản Việt hóa cho Story Mode (chơi đơn). Không vào Red Dead Online khi đang có mod trong thư mục game.")
                        .small()
                        .color(Color32::YELLOW),
                )
                .wrap(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban, egui::Button::new("1. Nạp khóa RDR2 (.DMP / secrets.bin)..."))
                    .on_hover_text("Chỉ làm 1 lần: mở game RDR2 tới menu chính → Task Manager → chuột phải RDR2.exe → Create memory dump file → chọn RDR2.DMP")
                    .clicked()
                {
                    tep_khoa_rdr2 = rfd::FileDialog::new()
                        .set_title("Chọn file RDR2.DMP (từ Task Manager) hoặc secrets.bin")
                        .add_filter("RDR2 dump / key", &["dmp", "bin"])
                        .pick_file();
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("2. Trích xuất chữ từ .rpf (OpenRAGE)"))
                    .clicked()
                {
                    hanh_dong = Some("trich_rpf");
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Tải & cài ASI Loader (dinput8.dll)"))
                    .clicked()
                {
                    hanh_dong = Some("cai_asi");
                }
                if ui.button("Mở trang tải Lenny's Mod Loader").clicked() {
                    ui.ctx()
                        .open_url(egui::OpenUrl::new_tab(crate::viet_hoa::rdr2::URL_TRANG_LML));
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Cài LML (.zip)..."))
                    .clicked()
                {
                    tep_lml_zip = rfd::FileDialog::new()
                        .set_title("Chọn file .zip Lenny's Mod Loader (lml_rdr_beta_*.zip)")
                        .add_filter("ZIP", &["zip"])
                        .pick_file();
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!ban, egui::Button::new("Kiểm tra lại")).clicked() {
                    hanh_dong = Some("quet_lai");
                }
                if ui.button("Mở thư mục game").clicked() {
                    duong_dan::mo_explorer(&thu_muc_game);
                }
                if ui.button("Mở cong_cu\\rdr2").clicked() {
                    let cc = crate::viet_hoa::rdr2::thu_muc_font();
                    let _ = std::fs::create_dir_all(&cc);
                    duong_dan::mo_explorer(&crate::viet_hoa::rdr2::thu_muc_cong_cu());
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Nạp thư mục chữ (.oxt/.xml/.json)..."))
                    .clicked()
                {
                    thu_muc_nhap = rfd::FileDialog::new()
                        .set_title("Chọn thư mục chứa .oxt, .yldb.xml hoặc .json")
                        .pick_folder();
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Nạp 1 file (.oxt/.xml/.json)..."))
                    .clicked()
                {
                    tep_nhap = rfd::FileDialog::new()
                        .add_filter("RDR2 text", &["oxt", "xml", "json"])
                        .pick_file();
                }
            });
        });

        the(ui, "DỮ LIỆU CHỮ, ƯU TIÊN & DỊCH THUẬT", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Mức ưu tiên:");
                for (ma, ten) in [
                    (0u8, "Tất cả".to_string()),
                    (1u8, format!("1. Giao diện ({})", theo_muc[0])),
                    (2u8, format!("2. Cốt truyện ({})", theo_muc[1])),
                    (3u8, format!("3. Thế giới mở ({})", theo_muc[2])),
                ] {
                    if ui.selectable_label(x.uu_tien_loc == ma, ten).clicked() {
                        x.uu_tien_loc = ma;
                    }
                }
            });
            if tong == 0 {
                ui.add(
                    egui::Label::new("Chưa có câu nào trong mức đang chọn. Hãy bấm \"Trích xuất chữ từ .rpf (OpenRAGE)\" ở trên để app tự tải OpenRAGE và trích toàn bộ câu tiếng Anh từ game.")
                        .wrap(),
                );
            } else {
                ui.label(format!(
                    "Đang chọn: {tong} câu • đã dịch {da} • còn {con} câu ({ky} ký tự)"
                ));
            }
            ui.horizontal_wrapped(|ui| {
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Dịch bằng AI local (Ollama)",
                    "Đang dịch AI",
                    crate::kieu::TIM,
                    !ban && con > 0,
                ) {
                    hanh_dong = Some("ai_local");
                }
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Dịch offline (miễn phí)",
                    "Đang dịch",
                    crate::kieu::TIM,
                    !ban && con > 0 && dich::offline::co_the_dung(),
                ) {
                    hanh_dong = Some("offline");
                }
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    &format!("Dịch bằng Claude (~{usd:.2} USD)"),
                    "Đang dịch",
                    crate::kieu::TIM,
                    !ban && con > 0 && dich::claude::co_khoa(),
                ) {
                    hanh_dong = Some("claude");
                }
                if dich::openai::co_cau_hinh()
                    && crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "Dịch bằng OpenAI",
                        "Đang dịch",
                        crate::kieu::TIM,
                        !ban && con > 0,
                    )
                {
                    hanh_dong = Some("openai");
                }
                if ui
                    .add_enabled(!ban && da > 0, egui::Button::new("AI local sửa câu dịch dở"))
                    .clicked()
                {
                    hanh_dong = Some("ai_sua");
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Nạp Kho kiến thức RDR2"))
                    .clicked()
                {
                    hanh_dong = Some("nap_kien_thuc");
                }
                if ui
                    .add_enabled(!ban && da > 0, egui::Button::new("Kiểm tra lỗi thẻ (QA)"))
                    .clicked()
                {
                    hanh_dong = Some("qa");
                }
                if ui
                    .add_enabled(!ban && tong > 0, egui::Button::new("Xuất CSV..."))
                    .clicked()
                {
                    tep_csv_xuat = rfd::FileDialog::new()
                        .set_file_name("rdr2_viet_hoa.csv")
                        .add_filter("CSV", &["csv"])
                        .save_file();
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Nạp CSV..."))
                    .clicked()
                {
                    tep_csv_nap = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .pick_file();
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban, egui::Button::new("Tạo font Việt có dấu (tự động từ game)"))
                    .on_hover_text("Tự trích font .gfx của RDR2, chèn 134 chữ tiếng Việt có dấu giữ nguyên nét chữ gốc vào cong_cu\\rdr2\\fonts")
                    .clicked()
                {
                    hanh_dong = Some("tao_font");
                }
                if ui
                    .add_enabled(!ban && da > 0, egui::Button::new("Cài vào game (có dấu)"))
                    .clicked()
                {
                    hanh_dong = Some("cai_co_dau");
                }
                if ui
                    .add_enabled(!ban && da > 0, egui::Button::new("Cài (không dấu)"))
                    .clicked()
                {
                    hanh_dong = Some("cai_khong_dau");
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Tạo khung LML (lml/VietHoa)"))
                    .clicked()
                {
                    hanh_dong = Some("tao_lml");
                }
                if da_cai
                    && ui
                        .add_enabled(!ban, egui::Button::new("Gỡ Việt hóa (lml/VietHoa)"))
                        .clicked()
                {
                    hanh_dong = Some("go_lml");
                }
            });
        });

        the(ui, "LỒNG TIẾNG RDR2 (.AWC + VIENEU)", |ui| {
            ui.add(
                egui::Label::new(format!(
                    "Gói âm thanh .awc đã quét: {so_awc} • VieNeu TTS: {} • Hỗ trợ thay thoại trong gói bank .awc qua Lenny's Mod Loader (lưu ý: chưa thay được stream nhạc/cutscene dài).",
                    if co_vieneu { "sẵn sàng" } else { "chưa thấy (Cài đặt → Tải công cụ)" }
                ))
                .wrap(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban, egui::Button::new("1. Quét gói âm thanh (.awc)"))
                    .clicked()
                {
                    hanh_dong = Some("quet_awc");
                }
                if ui
                    .add_enabled(!ban && so_awc > 0, egui::Button::new("2. Xuất bảng CSV lồng tiếng..."))
                    .clicked()
                {
                    tep_awc_csv_xuat = rfd::FileDialog::new()
                        .set_file_name("rdr2_long_tieng.csv")
                        .add_filter("CSV", &["csv"])
                        .save_file();
                }
                if ui
                    .add_enabled(!ban && co_vieneu, egui::Button::new("3. Lồng tiếng từ CSV (VieNeu) & cài LML..."))
                    .clicked()
                {
                    if let Some(csv_p) = rfd::FileDialog::new()
                        .set_title("Chọn file CSV lồng tiếng RDR2 (awc_vpath, clip_name, viet_text)")
                        .add_filter("CSV", &["csv"])
                        .pick_file()
                    {
                        if let Some(wav_p) = rfd::FileDialog::new()
                            .set_title("Chọn file giọng mẫu (.wav) để VieNeu đọc")
                            .add_filter("WAV", &["wav"])
                            .pick_file()
                        {
                            tep_awc_long = Some((csv_p, wav_p));
                        }
                    }
                }
            });
        });

        drop(g);
        if let Some(p) = tep_awc_csv_xuat {
            chay_nen(&self.tt, o, "Đang xuất bảng CSV âm thanh RDR2", move |x, bc| {
                let x = x.as_ref().ok_or("chưa mở được game")?;
                let n = x
                    .xuat_csv_am_thanh_mau(&p, &|m| bc.bao(m))
                    .map_err(|e| e.to_string())?;
                Ok(format!("Đã xuất {n} clip âm thanh mẫu ra {}", p.display()))
            });
            return;
        }
        if let Some((csv_p, wav_p)) = tep_awc_long {
            chay_nen(&self.tt, o, "Đang lồng tiếng RDR2 bằng VieNeu", move |x, bc| {
                let x = x.as_mut().ok_or("chưa mở được game")?;
                let (so_awc, so_clip) = x
                    .long_tieng_bang_csv(&csv_p, &wav_p, &|m| bc.bao(m))
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "Đã lồng tiếng {so_clip} clip và đóng gói {so_awc} file .awc vào lml/VietHoa!"
                ))
            });
            return;
        }
        if let Some(p) = tep_khoa_rdr2 {
            chay_nen(&self.tt, o, "Đang nạp khóa giải mã RDR2 (OpenRAGE)", move |x, bc| {
                let x = x.as_mut().ok_or("chưa mở được game")?;
                x.nap_khoa_rdr2(&p, &|m| bc.bao(m)).map_err(|e| e.to_string())
            });
            return;
        }
        if let Some(p) = tep_lml_zip {
            chay_nen(&self.tt, o, "Đang cài LML / ASI Loader vào game", move |x, bc| {
                let x = x.as_mut().ok_or("chưa mở được game")?;
                let n = x.cai_lml_tu_zip(&p, &|m| bc.bao(m)).map_err(|e| e.to_string())?;
                Ok(format!("Đã giải nén {n} file vào thư mục game."))
            });
            return;
        }
        if let Some(dir) = thu_muc_nhap {
            chay_nen(&self.tt, o, "Đang nạp thư mục chữ RDR2", move |x, bc| {
                let x = x.as_mut().ok_or("chưa mở được game")?;
                let n = x.nap_thu_muc_chu(&dir, &|m| bc.bao(m)).map_err(|e| e.to_string())?;
                Ok(format!("Đã nạp {n} mục chữ cho Red Dead Redemption 2."))
            });
            return;
        }
        if let Some(p) = tep_nhap {
            chay_nen(&self.tt, o, "Đang nạp file chữ RDR2", move |x, _| {
                let x = x.as_mut().ok_or("chưa mở được game")?;
                let n = x.nap_tu_tep(&p).map_err(|e| e.to_string())?;
                Ok(format!("Đã nạp {n} mục chữ cho Red Dead Redemption 2."))
            });
            return;
        }
        if let Some(p) = tep_csv_xuat {
            chay_nen(&self.tt, o, "Đang xuất CSV RDR2", move |x, _| {
                let x = x.as_ref().ok_or("chưa mở được game")?;
                let n = x.xuat_csv(&p).map_err(|e| e.to_string())?;
                Ok(format!("Đã xuất {n} dòng ra {}", p.display()))
            });
            return;
        }
        if let Some(p) = tep_csv_nap {
            chay_nen(&self.tt, o, "Đang nạp CSV RDR2", move |x, _| {
                let x = x.as_mut().ok_or("chưa mở được game")?;
                let n = x.nap_csv(&p).map_err(|e| e.to_string())?;
                Ok(format!("Đã nạp {n} câu dịch từ CSV vào bộ nhớ."))
            });
            return;
        }
        match hanh_dong {
            Some("quet_lai") => {
                chay_nen(&self.tt, o, "Đang kiểm tra lại thư mục RDR2", |x, _| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    x.quet_lai();
                    Ok("Đã cập nhật trạng thái thư mục Red Dead Redemption 2.".into())
                });
            }
            Some("trich_rpf") => {
                chay_nen(&self.tt, o, "Đang trích xuất chữ RDR2 từ .rpf", |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let n = x.trich_xuat_tu_rpf(&|m| bc.bao(m)).map_err(|e| e.to_string())?;
                    Ok(format!("Đã trích xuất và nạp {n} mục chữ RDR2."))
                });
            }
            Some("cai_asi") => {
                chay_nen(&self.tt, o, "Đang tải & cài ASI Loader (dinput8.dll)", |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let p = x
                        .tai_va_cai_asi_loader(&|m| bc.bao(m))
                        .map_err(|e| e.to_string())?;
                    Ok(format!("Đã cài ASI Loader tại {}", p.display()))
                });
            }
            Some("tao_font") => {
                chay_nen(&self.tt, o, "Đang tạo font tiếng Việt có dấu cho RDR2", |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let (so_tep, tong_chu) = x
                        .tao_font_viet_tu_game(&|m| bc.bao(m))
                        .map_err(|e| e.to_string())?;
                    Ok(format!(
                        "Đã tạo {so_tep} file font tiếng Việt ({tong_chu} ký tự có dấu) vào cong_cu\\rdr2\\fonts! Bây giờ bạn có thể bấm \"Cài vào game (có dấu)\"."
                    ))
                });
            }
            Some("quet_awc") => {
                chay_nen(&self.tt, o, "Đang quét gói âm thanh .awc của RDR2", |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let n = x
                        .quet_am_thanh_awc(&|m| bc.bao(m))
                        .map_err(|e| e.to_string())?;
                    Ok(format!("Đã quét thấy {n} gói âm thanh .awc trong RDR2."))
                });
            }
            Some("tao_lml") => {
                chay_nen(&self.tt, o, "Đang tạo khung LML VietHoa", |x, _| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let p = x.tao_khung_lml().map_err(|e| e.to_string())?;
                    Ok(format!("Đã tạo khung mod LML tại {}", p.display()))
                });
            }
            Some("go_lml") => {
                chay_nen(&self.tt, o, "Đang gỡ Việt hóa RDR2", |x, _| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    x.go_lml().map_err(|e| e.to_string())?;
                    Ok("Đã gỡ thư mục lml/VietHoa khỏi game.".into())
                });
            }
            Some("cai_co_dau") | Some("cai_khong_dau") => {
                let khong_dau = hanh_dong == Some("cai_khong_dau");
                chay_nen(&self.tt, o, "Đang cài Việt hóa RDR2 vào LML", move |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let n = x
                        .cai_vao_game(khong_dau, &|m| bc.bao(m))
                        .map_err(|e| e.to_string())?;
                    Ok(format!("Đã xuất {n} file vào lml/VietHoa (không dấu: {khong_dau})."))
                });
            }
            Some("ai_local") => {
                chay_nen(&self.tt, o, "Đang dịch RDR2 bằng AI local", |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let cau = x.cau_chua_dich();
                    x.viec.chay_ai_local(cau, bc).map_err(|e| e.to_string())?;
                    Ok("Đã dịch xong bằng AI local.".into())
                });
            }
            Some("offline") => {
                chay_nen(&self.tt, o, "Đang dịch offline RDR2", |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let cau = x.cau_chua_dich();
                    x.viec.chay_offline(cau, bc).map_err(|e| e.to_string())?;
                    Ok("Đã dịch xong các câu hiện có.".into())
                });
            }
            Some("claude") => {
                let gh = self.gioi_han;
                chay_nen(&self.tt, o, "Đang dịch RDR2 bằng Claude", move |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let cau = x.cau_chua_dich();
                    x.viec.chay_claude(cau, gh, bc).map_err(|e| e.to_string())?;
                    Ok("Đã dịch xong bằng Claude.".into())
                });
            }
            Some("openai") => {
                chay_nen(&self.tt, o, "Đang dịch RDR2 bằng OpenAI", move |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let cau = x.cau_chua_dich();
                    x.viec.chay_openai(cau, bc).map_err(|e| e.to_string())?;
                    Ok("Đã dịch xong bằng OpenAI.".into())
                });
            }
            Some("ai_sua") => {
                chay_nen(&self.tt, o, "AI local đang soát câu RDR2", |x, bc| {
                    let x = x.as_mut().ok_or("chưa mở được game")?;
                    let kq = x.viec.ai_soat(false, bc).map_err(|e| e.to_string())?;
                    Ok(format!("AI đã soát xong: sửa {} câu.", kq.thay_doi.len()))
                });
            }
            Some("nap_kien_thuc") => {
                chay_nen(&self.tt, o, "Đang nạp Kho kiến thức RDR2", |_, _| {
                    let n = crate::kho_kien_thuc::nap_kien_thuc_rdr2_mac_dinh()
                        .map_err(|e| e.to_string())?;
                    if n == 0 {
                        Ok("Kho kiến thức RDR2 đã có sẵn trước đó.".into())
                    } else {
                        Ok(format!("Đã nạp {n} mục Kho kiến thức RDR2 cho AI local."))
                    }
                });
            }
            Some("qa") => {
                chay_nen(&self.tt, o, "Đang kiểm tra lỗi thẻ RDR2", |x, _| {
                    let x = x.as_ref().ok_or("chưa mở được game")?;
                    let (da_dich, loi, mau) = x.kiem_tra_qa();
                    if loi == 0 {
                        Ok(format!(
                            "QA đạt chuẩn: đã kiểm {da_dich} câu dịch, không có lỗi thẻ ~...~!"
                        ))
                    } else {
                        Ok(format!(
                            "QA kiểm {da_dich} câu → phát hiện {loi} câu lệch thẻ ~...~. Ví dụ:\n{}",
                            mau.join("\n")
                        ))
                    }
                });
            }
            _ => {}
        }
    }

    fn ve_cd(&mut self, ui: &mut egui::Ui) {
        let Some(o) = self.cd.clone() else { return };
        let ban = self.dang_ban();
        let Ok(g) = o.try_lock() else {
            ui.label(RichText::new("Crimson Desert: đang làm việc nền...").weak());
            return;
        };
        let Some(cd) = g.as_ref() else {
            if !ban {
                ui.label(
                    RichText::new("Chưa đọc được chữ của game (xem lỗi ở trên).")
                        .color(Color32::LIGHT_RED),
                );
            }
            return;
        };
        self.dung = cd.viec.dung.clone();
        *self.dung_g.lock().unwrap() = self.dung.clone();
        let so_bo_nho = cd.viec.bo_nho.lock().map(|b| b.len()).unwrap_or(0);
        crate::kieu::chip_chon(
            ui,
            &mut self.cd_tab,
            &[
                (0, "Việt hóa chữ"),
                (1, "Mod Game"),
                (2, "Lồng tiếng"),
                (3, "Xuất gói DMM"),
            ],
        );
        ui.add_space(12.0);
        let mut lam: Option<&str> = None;
        if self.cd_tab == 0 {
            if self.cd_tk.as_ref().map(|t| t.0) != Some(so_bo_nho) && !ban {
                let tk = cd.thong_ke();
                self.cd_tk = Some((so_bo_nho, tk, cd.viec.uoc_tinh_usd(tk.3)));
            }
            let Some((_, (tong, da, con, ky_con), usd)) = self.cd_tk else {
                return;
            };
            let thay_doi = cd.thay_doi.clone();
            the(ui, "Tiến độ bản dịch", |ui| {
                if let Some(t) = &thay_doi {
                    ui.label(RichText::new(t).color(Color32::from_rgb(240, 200, 90)));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::kieu::dam(format!("{da} / {tong} câu")).size(22.0));
                    ui.label(format!("Còn {con} câu · {ky_con} ký tự"));
                });
                crate::kieu::thanh_nho(ui, Some(da as f32 / tong.max(1) as f32), crate::kieu::CYAN);
                ui.add_space(10.0);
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
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "AI local sửa câu dịch dở",
                        "Đang soát",
                        crate::kieu::TIM,
                        !ban,
                    ) {
                        lam = Some("ai_sua");
                    }
                    ui.label("Giới hạn mỗi lần:");
                    for g in [1.0, 2.0, 5.0] {
                        ui.selectable_value(&mut self.gioi_han, g, format!("{g:.0} USD"));
                    }
                });
                ui.label(RichText::new("Giữ nguyên tiếng Anh: tên nhân vật, tên riêng, tên vật phẩm. Câu đã dịch được lưu lại, lần sau chỉ dịch câu mới.").small().weak());
            });
        } else if self.cd_tab == 3 {
            the(ui, "Xuất gói DMM", |ui| {
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Xuất gói Việt hóa ra Desktop",
                    "Đang xuất",
                    crate::kieu::TIM,
                    !ban && so_bo_nho > 0,
                ) {
                    lam = Some("goi");
                }
                ui.label(RichText::new("Game 2.04+ không cho sửa file trực tiếp: trong DMM tắt gói cũ > Import file VietHoa_CrimsonDesert.zip > bật > Mount Mods. Vào game để ngôn ngữ English.").small().weak());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.xuat_chu, "Gói Việt hóa chữ");
                    ui.checkbox(&mut self.xuat_long, "Gói lồng tiếng (A + B)");
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "Xuất gói ra thư mục...",
                        "Đang xuất",
                        crate::kieu::XANH_BIEN,
                        !ban && (self.xuat_chu || self.xuat_long),
                    ) {
                        lam = Some("xuat_thu_muc");
                    }
                });
                ui.label(RichText::new("Tự chọn thư mục (USB, ổ khác...) để cất hoặc chia sẻ. Gói chữ được ghi mới từ bản dịch hiện có; gói lồng tiếng chép từ file LongTieng_*.zip đã lồng xong.").small().weak());
            });
        } else if self.cd_tab == 1 {
            the(ui, "Mod Game", |ui| {
                ui.label("Thoát game trước khi cài hoặc gỡ.");
                ui.add_space(4.0);
                let dich_hien_tai = self
                    .cd_mod_ra
                    .clone()
                    .unwrap_or_else(duong_dan::desktop);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Thư mục xuất:");
                    ui.label(
                        RichText::new(dich_hien_tai.display().to_string())
                            .monospace()
                            .color(crate::kieu::CHU_PHU),
                    );
                    if ui.button("Chọn thư mục...").clicked() {
                        if let Some(p) = duong_dan::chon_thu_muc_xuat(
                            "Chọn thư mục xuất mod (nên chọn ổ D: / E:)",
                            Some(&dich_hien_tai),
                            false,
                            "Xuất mod Việt hóa",
                        ) {
                            self.cd_mod_ra = Some(p);
                        }
                    }
                    if self.cd_mod_ra.is_some() && ui.button("Về Desktop").clicked() {
                        self.cd_mod_ra = None;
                    }
                });
                ui.add_space(6.0);
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Quét lại dữ liệu game mới",
                    "Đang quét game",
                    crate::kieu::XANH_BIEN,
                    !ban,
                ) {
                    lam = Some("quet_game");
                }
                ui.label(
                    RichText::new(
                        "Bấm nút này sau mỗi lần game cập nhật (nên Unmount mod cũ trong DMM trước) để đọc lại dữ liệu game mới nhất trước khi tạo mod.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(crate::kieu::dam("Hiện rương hiếm trên bản đồ").size(18.0));
                ui.label(
                    RichText::new(
                        "Tạo 1 bản mod duy nhất (RuongHiem.json) với khoảng cách bạn chọn. Tắt mod rương cũ và TreasureSeeker trước khi bật.",
                    )
                    .color(crate::kieu::CHU_PHU),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Khoảng cách hiển thị:");
                    ui.add(
                        egui::Slider::new(&mut self.cd_ruong_m, 10..=5000)
                            .suffix(" m")
                            .logarithmic(true),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Chọn nhanh:").small().weak());
                    for muc in [50u32, 100, 200, 500, 1000, 3000] {
                        if ui
                            .selectable_label(self.cd_ruong_m == muc, format!("{muc} m"))
                            .clicked()
                        {
                            self.cd_ruong_m = muc;
                        }
                    }
                });
                ui.add_space(4.0);
                let ten_nut = format!("Tạo mod hiện rương hiếm ({} m)", self.cd_ruong_m);
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    &ten_nut,
                    "Đang xử lý",
                    crate::kieu::TIM,
                    !ban,
                ) {
                    lam = Some("ruong");
                }
                for (id, title, detail, button, color) in [
                    ("tui", "Tăng ô chứa đồ", "AnToan · Balo 732 ô, kho và tủ 1.440 ô. TatCa · Balo 1.440 ô. Chỉ nhập một bản và sao lưu dữ liệu chơi trước khi dùng.", "Tạo mod tăng ô chứa đồ", crate::kieu::XANH),
                    ("bang", "Thú cưỡi và rương", "Xuất bảng dữ liệu để làm mod. Công cụ chỉ đọc game và chưa tạo mod bắt ngựa.", "Xuất bảng dữ liệu", crate::kieu::XANH_BIEN),
                ] {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(crate::kieu::dam(title).size(18.0));
                    ui.label(RichText::new(detail).color(crate::kieu::CHU_PHU));
                    ui.add_space(4.0);
                    if crate::kieu::nut_tien_do(ui, "viet_hoa", button, "Đang xử lý", color, !ban) {
                        lam = Some(id);
                    }
                }
            });
        } else {
            let mut am_db = self.am_db;
            let tt_am = self.tt.clone();
            let lv_cd = crate::viet_hoa::tomb_raider::thu_muc_lam_viec(&cd.thu_muc_game);
            the(ui, "LỒNG TIẾNG VIỆT (VieNeu + Wwise)", |ui| {
                let co = crate::viet_hoa::giong_vieneu::tim_vieneu().is_some()
                    && crate::viet_hoa::wwise::tim_wwise_console().is_some();
                if !co {
                    ui.label(
                        RichText::new(
                            "Cần app VieNeu (bản GPU) và Wwise (WwiseConsole.exe) trên máy.",
                        )
                        .color(Color32::YELLOW),
                    );
                }
                if let Some(tb) = crate::am_luong::ve(
                    ui,
                    crate::am_luong::Loai::Game,
                    &mut am_db,
                    6.0,
                    &[lv_cd.join("A"), lv_cd.join("B")],
                ) {
                    tt_am.lock().unwrap().thong_bao = tb;
                }
                ui.horizontal_wrapped(|ui| {
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "Lồng nhân vật có tên (A)",
                        "Đang lồng",
                        crate::kieu::CAM,
                        !ban && co && so_bo_nho > 0,
                    ) {
                        lam = Some("long_a");
                    }
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "Lồng dân thường (B)",
                        "Đang lồng",
                        crate::kieu::CAM,
                        !ban && co && so_bo_nho > 0,
                    ) {
                        lam = Some("long_b");
                    }
                    if crate::kieu::nut_tien_do(
                        ui,
                        "viet_hoa",
                        "Sao lưu lồng tiếng ra thư mục...",
                        "Đang sao lưu",
                        crate::kieu::XANH_BIEN,
                        !ban,
                    ) {
                        lam = Some("sao_luu");
                    }
                });
                ui.add_space(6.0);
                if ui
                    .button("Gán giọng từng nhân vật / Boss (mở bảng lớn)...")
                    .clicked()
                {
                    self.cd_mo_gan_giong = true;
                    self.cd_pb_cache = None;
                }
                ui.add_space(4.0);
                ui.label(RichText::new("Cần dịch chữ trước. Giọng mẫu lấy từ chính giọng gốc của từng người (hoặc giọng riêng trong giong_rieng\\phan_bo.json). Rất lâu và nặng (hàng chục GB): tắt game, đóng VieNeu, cắm sạc. Chạy lại = làm tiếp. Xong ra Desktop file LongTieng_*.zip > DMM Import, bật, Mount Mods.").small().weak());
            });
            if self.cd_mo_gan_giong {
                if self
                    .cd_pb_cache
                    .as_ref()
                    .is_none_or(|(p, _, _)| p != &lv_cd)
                {
                    let (ds, wav) = crate::viet_hoa::cd_giong::doc_phan_bo_a(&lv_cd);
                    self.cd_pb_cache = Some((lv_cd.clone(), ds, wav));
                }
                let mut mo = self.cd_mo_gan_giong;
                let mut tai_lai = false;
                let mut doi_giong: Option<(String, String)> = None;
                egui::Window::new("Gán giọng nhân vật / Boss (Phần A)")
                    .id(egui::Id::new("cd_win_gan_giong"))
                    .open(&mut mo)
                    .resizable(true)
                    .collapsible(false)
                    .default_size([980.0, 640.0])
                    .min_size([720.0, 420.0])
                    .show(ui.ctx(), |ui| {
                        ui.label(
                            RichText::new(
                                "Gõ tên nhân vật hoặc boss (chỉ cần gần đúng) để tìm nhanh và đổi giọng. Sau khi đổi, đóng bảng và bấm 'Lồng nhân vật có tên (A)' để lồng lại riêng nhân vật đó.",
                            )
                            .small()
                            .weak(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Tìm tên:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.cd_tim_nv)
                                    .desired_width(280.0)
                                    .hint_text("vd: kliff, faceless, masked liberator, witch..."),
                            );
                            if !self.cd_tim_nv.is_empty() && ui.button("Xóa").clicked() {
                                self.cd_tim_nv.clear();
                            }
                            ui.checkbox(&mut self.cd_chi_boss, "Chỉ hiện Boss");
                            if ui.button("Tải lại").clicked() {
                                tai_lai = true;
                            }
                        });
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(6.0);
                        if let Some((_, ds, wav)) = self.cd_pb_cache.as_ref() {
                            if ds.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "Chưa có dữ liệu trong giong_rieng\\phan_bo.json (mục A).",
                                    )
                                    .weak(),
                                );
                            } else if wav.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "Chưa có file giọng .wav nào trong thư mục giong_rieng.",
                                    )
                                    .weak(),
                                );
                            } else {
                                let mut khop: Vec<(usize, bool, &str, &str)> = ds
                                    .iter()
                                    .filter_map(|(nv, g)| {
                                        let boss = crate::viet_hoa::cd_giong::la_boss(nv, g);
                                        if self.cd_chi_boss && !boss {
                                            return None;
                                        }
                                        crate::viet_hoa::cd_giong::khop_gan_dung(
                                            &self.cd_tim_nv,
                                            nv,
                                        )
                                        .map(|diem| (diem, boss, nv.as_str(), g.as_str()))
                                    })
                                    .collect();
                                khop.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(b.2)));
                                ui.label(
                                    RichText::new(format!(
                                        "Tổng cộng {} nhân vật (cuộn xuống để xem hết)",
                                        khop.len()
                                    ))
                                    .small()
                                    .weak(),
                                );
                                ui.add_space(6.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("cd_win_scroll_giong")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        for hang in khop.chunks(3) {
                                            ui.columns(3, |cols| {
                                                for (idx, &(_, boss, nv, g_cu)) in
                                                    hang.iter().enumerate()
                                                {
                                                    cols[idx].group(|ui| {
                                                        ui.set_width(ui.available_width());
                                                        ui.horizontal_wrapped(|ui| {
                                                            let ten_dep = nv
                                                                .strip_prefix("unique_")
                                                                .unwrap_or(nv);
                                                            ui.label(crate::kieu::dam(ten_dep));
                                                            if boss {
                                                                ui.label(
                                                                    RichText::new("[BOSS]")
                                                                        .strong()
                                                                        .small()
                                                                        .color(crate::kieu::CAM),
                                                                );
                                                            }
                                                        });
                                                        ui.label(
                                                            RichText::new(nv).small().weak(),
                                                        );
                                                        ui.add_space(2.0);
                                                        let mut chon = g_cu.to_string();
                                                        egui::ComboBox::from_id_salt(format!(
                                                            "cd_gv_{nv}"
                                                        ))
                                                        .selected_text(&chon)
                                                        .width(ui.available_width().min(240.0))
                                                        .show_ui(ui, |ui| {
                                                            for f in wav {
                                                                ui.selectable_value(
                                                                    &mut chon,
                                                                    f.clone(),
                                                                    f,
                                                                );
                                                            }
                                                        });
                                                        if chon != g_cu {
                                                            doi_giong =
                                                                Some((nv.to_string(), chon));
                                                        }
                                                    });
                                                }
                                            });
                                            ui.add_space(6.0);
                                        }
                                    });
                            }
                        }
                    });
                self.cd_mo_gan_giong = mo;
                if let Some((nv, g_moi)) = doi_giong {
                    match crate::viet_hoa::cd_giong::gan_giong_a(&lv_cd, &nv, &g_moi) {
                        Ok(()) => {
                            if let Some((_, ds, _)) = self.cd_pb_cache.as_mut() {
                                if let Some(item) = ds.iter_mut().find(|(k, _)| k == &nv) {
                                    item.1 = g_moi.clone();
                                }
                            }
                            tt_am.lock().unwrap().thong_bao = format!(
                                "Đã gán giọng {g_moi} cho {nv}. Bấm 'Lồng nhân vật có tên (A)' để lồng lại riêng nhân vật này."
                            );
                        }
                        Err(e) => {
                            tt_am.lock().unwrap().thong_bao =
                                format!("Lỗi lưu giọng cho {nv}: {e}");
                        }
                    }
                } else if tai_lai {
                    self.cd_pb_cache = None;
                }
            }
            self.am_db = am_db;
        }
        drop(g);
        let am_db = self.am_db;
        let gioi_han = self.gioi_han;
        match lam {
            Some("ai_sua") => self.chay_cd("AI local đang soát bản dịch", |cd, bc| {
                let cap = cd.viec.cau_nghi_van(400);
                let n = cd.viec.ai_sua(cap, bc).map_err(|e| e.to_string())?;
                Ok(format!("AI đã sửa {n} câu dịch dở. Bấm lại để soát tiếp phần còn lại, rồi Xuất gói Việt hóa."))
            }),
            Some("offline") => self.chay_cd("Đang dịch offline", move |cd, bc| {
                let ds = cd.cau_can_dich();
                let xong = cd.viec.chay_offline(ds, bc).map_err(|e| e.to_string())?;
                Ok(if xong {
                    "Đã dịch offline. Mở Xuất gói DMM để đóng gói.".to_string()
                } else {
                    format!("Chưa dịch hết: còn {} câu (đã thử lại, danh sách ở cau_chua_dich.txt trong thư mục dữ liệu game). Bấm dịch lần nữa để thử tiếp.", cd.viec.loi)
                })
            }),
            Some("claude") => self.chay_cd("Đang dịch bằng Claude", move |cd, bc| {
                let ds = cd.cau_can_dich();
                let xong = cd
                    .viec
                    .chay_claude(ds, gioi_han, bc)
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "{} • tốn {:.3} USD",
                    if xong {
                        "Đã dịch bằng Claude"
                    } else {
                        "Chưa dịch hết (bị dừng, chạm giới hạn USD hoặc còn câu hỏng, xem nhật ký) – bấm lại để dịch tiếp"
                    },
                    cd.viec.tien
                ))
            }),
            Some(k @ ("long_a" | "long_b")) => {
                let phan = if k == "long_a" { 'A' } else { 'B' };
                self.chay_cd("Đang lồng tiếng", move |cd, bc| {
                    let _thuc = duong_dan::GiuMayThuc::moi();
                    let _ai = crate::ai_local::KhoaLongTieng::vao().map_err(|e| e.to_string())?;
                    let dung = cd.viec.dung.clone();
                    dung.store(false, Ordering::SeqCst);
                    let lv = crate::viet_hoa::tomb_raider::thu_muc_lam_viec(&cd.thu_muc_game);
                    let ten = if phan == 'A' { "LongTieng_NhanVat.zip" } else { "LongTieng_DanThuong.zip" };
                    let zip = duong_dan::desktop().join(ten);
                    let kq = cd
                        .long_tieng_phan(phan, &lv, &zip, 6.0 + am_db, &dung, &|s| bc.bao(s), &|a, b, s| {
                            bc.tien_do(a, b, 0.0);
                            bc.bao(&format!("{s} ({a}/{b})"));
                        })
                        .map_err(|e| e.to_string())?;
                    Ok(match kq {
                        None => "Đã dừng – bấm lại để làm tiếp.".to_string(),
                        Some(k) => {
                            duong_dan::mo_explorer(&zip);
                            format!(
                                "Xong {} câu của {} giọng (thiếu giọng mẫu: {}). Gói: Desktop\\{ten}",
                                k.cau, k.giong, k.thieu_mau.len()
                            )
                        }
                    })
                });
            }
            Some("sao_luu") => {
                if let Some(dich) = duong_dan::chon_thu_muc_xuat(
                    "Chọn thư mục để sao lưu lồng tiếng (nên chọn ổ D: / E:)",
                    None,
                    false,
                    "Sao lưu lồng tiếng",
                ) {
                    self.chay_cd("Đang sao lưu lồng tiếng", move |cd, bc| {
                        let lv = crate::viet_hoa::tomb_raider::thu_muc_lam_viec(&cd.thu_muc_game);
                        let ra = dich.join("SaoLuu_LongTieng");
                        let mut so = 0usize;
                        let mut ghi: Vec<String> = Vec::new();
                        let mut cho: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
                        for t in GOI_LONG_TIENG {
                            let nguon = duong_dan::desktop().join(t);
                            if nguon.is_file() {
                                cho.push((nguon, ra.join(t)));
                                ghi.push(t.to_string());
                            }
                        }
                        for ph in ["A", "B"] {
                            for e in std::fs::read_dir(lv.join(ph)).into_iter().flatten().flatten() {
                                let ten = e.file_name().to_string_lossy().to_string();
                                if ten.starts_with("_wem") && e.path().is_dir() {
                                    let mut c = vec![e.path()];
                                    while let Some(d) = c.pop() {
                                        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                                            let fp = f.path();
                                            if fp.is_dir() {
                                                c.push(fp);
                                            } else if let Ok(rel) = fp.strip_prefix(lv.join(ph)) {
                                                cho.push((fp.clone(), ra.join(ph).join(rel)));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let tong = cho.len();
                        if tong == 0 {
                            return Err("chưa có file lồng tiếng nào để sao lưu (lồng xong mới có)".into());
                        }
                        for (i, (a, b)) in cho.into_iter().enumerate() {
                            if let Some(d) = b.parent() {
                                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                            }
                            std::fs::copy(&a, &b).map_err(|e| format!("{}: {e}", a.display()))?;
                            so += 1;
                            if i % 200 == 0 {
                                bc.tien_do(i, tong, 0.0);
                                bc.bao(&format!("Đang chép {i}/{tong}"));
                            }
                        }
                        duong_dan::mo_explorer(&ra);
                        Ok(format!("Đã sao lưu {so} file vào {} (gói zip: {})", ra.display(), if ghi.is_empty() { "chưa có".into() } else { ghi.join(", ") }))
                    });
                }
            }
            Some("xuat_thu_muc") => {
                let (chu, long) = (self.xuat_chu, self.xuat_long);
                if let Some(dich) = duong_dan::chon_thu_muc_xuat(
                    "Chọn thư mục để xuất gói (nên chọn ổ D: / E:)",
                    None,
                    false,
                    "Xuất gói Việt hóa / lồng tiếng",
                ) {
                    self.chay_cd("Đang xuất gói ra thư mục", move |cd, bc| {
                        xuat_ra_thu_muc(cd, &dich, chu, long, bc)
                    });
                }
            }
            Some("goi") => self.chay_cd("Đang xuất gói cho DMM", |cd, _| {
                let p = duong_dan::desktop().join(vcd::TEN_GOI);
                let n = cd.xuat_goi(&p).map_err(|e| e.to_string())?;
                duong_dan::mo_explorer(&p);
                Ok(format!(
                    "Đã xuất gói ({n} câu tiếng Việt) ra Desktop: {}",
                    vcd::TEN_GOI
                ))
            }),
            Some("zoom_on") => self.chay_cd("Đang cài bản thử rương", |cd, _| {
                vcd::zoom::install(&cd.thu_muc_game).map_err(|e| format!("{e:#}"))?;
                Ok("Đã thêm RuongZoom-27311695 vào mods. Bật Ruong - Zoom Test trong DMM, chọn Mount Mods rồi thử thu phóng bản đồ gần rương chưa mở.".to_string())
            }),
            Some("zoom_off") => self.chay_cd("Đang gỡ bản thử rương", |cd, _| {
                vcd::zoom::disable(&cd.thu_muc_game).map_err(|e| format!("{e:#}"))?;
                Ok("Đã chuyển bản thử ra ngoài mods. Chọn Mount Mods lại trong DMM.".to_string())
            }),
            Some("quet_game") => self.chay_cd("Đang quét lại dữ liệu game mới", |cd, _| {
                vcd::quet_lai_game(&cd.thu_muc_game).map_err(|e| e.to_string())
            }),
            Some("ruong") => {
                let m = self.cd_ruong_m;
                let goc_ra = self.cd_mod_ra.clone().unwrap_or_else(duong_dan::desktop);
                self.chay_cd(
                    &format!("Đang tạo mod hiện rương hiếm ({m} m)"),
                    move |cd, _| {
                        let ra = goc_ra.join("Mod_HienRuongHiem");
                        let ds = vcd::tao_mod_ruong(&cd.thu_muc_game, &ra, m)
                            .map_err(|e| e.to_string())?;
                        duong_dan::mo_explorer(&ra);
                        Ok(format!(
                            "Đã tạo mod tại {}\n{}",
                            ra.display(),
                            ds.join("\n")
                        ))
                    },
                );
            }
            Some("bang") => {
                let goc_ra = self.cd_mod_ra.clone().unwrap_or_else(duong_dan::desktop);
                self.chay_cd("Đang xuất bảng thú cưỡi và rương", move |cd, bc| {
                    let ra = goc_ra.join("BangThuCuoi_CrimsonDesert");
                    let ds = vcd::xuat_bang_thu_cuoi(&cd.thu_muc_game, &ra, &|s| bc.bao(s))
                        .map_err(|e| e.to_string())?;
                    duong_dan::mo_explorer(&ra);
                    Ok(format!("Đã xuất {} file tại {}", ds.len(), ra.display()))
                });
            }
            Some("tui") => {
                let goc_ra = self.cd_mod_ra.clone().unwrap_or_else(duong_dan::desktop);
                self.chay_cd("Đang tạo mod tăng ô chứa đồ", move |cd, _| {
                    let ra = goc_ra.join("Mod_TangO_CrimsonDesert");
                    let bc = cd.tao_mod_tui_do(&ra).map_err(|e| e.to_string())?;
                    duong_dan::mo_explorer(&ra);
                    Ok(format!(
                        "Đã tạo mod tại {}:\n{}",
                        ra.display(),
                        bc.join("\n")
                    ))
                });
            }
            _ => {}
        }
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        ui.heading("Việt hóa game");
        if self.cd.is_none() {
            ui.label("Chọn game để dịch, kiểm tra bản dịch và cài vào game.");
        }
        ui.add_space(8.0);
        if self.games.is_none() {
            if let Some(g) = self.dang_tim.lock().unwrap().take() {
                self.games = Some(g);
            } else {
                static DA_GOI: AtomicBool = AtomicBool::new(false);
                if !DA_GOI.swap(true, Ordering::SeqCst) {
                    let o = self.dang_tim.clone();
                    std::thread::spawn(move || *o.lock().unwrap() = Some(tim_game::tim_tat_ca()));
                }
                ui.label("Đang tìm game trên máy...");
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
        }

        // ---- thư viện game ----
        let mut mo: Option<usize> = None;
        let mut mo_cd: Option<usize> = None;
        let mut mo_tr: Option<usize> = None;
        let mut mo_rdr2: Option<usize> = None;
        let mut mo_eng: Option<usize> = None;
        let mut tim_lai = false;
        let mut bo_tay: Option<PathBuf> = None;
        // Đã chọn game > thu gọn thư viện thành 1 dòng cho gọn
        if let Some(i) = self.chon {
            let mut doi = false;
            the(ui, "GAME ĐANG CHỌN", |ui| {
                ui.horizontal(|ui| {
                    let g = &self.games.as_ref().unwrap()[i];
                    ui.label(RichText::new(&g.ten).strong().size(18.0));
                    ui.label(
                        RichText::new(g.thu_muc.display().to_string())
                            .small()
                            .weak(),
                    );
                    if ui
                        .add_enabled(!self.dang_ban(), egui::Button::new("Đổi game"))
                        .clicked()
                    {
                        doi = true;
                    }
                });
            });
            if doi {
                self.chon = None;
                self.viec = None;
                self.cd = None;
                self.tr = None;
                self.rdr2 = None;
                self.eng = None;
                *self.tt.lock().unwrap() = TienTrinh::default();
                return;
            }
        } else {
            the(ui, "THƯ VIỆN GAME", |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Tìm lại game").clicked() { tim_lai = true; }
                    if ui.button("+ Chọn file game (.exe)").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Game", &["exe"]).pick_file() {
                            tim_game::them_tu_tep(&p);
                            tim_lai = true;
                        }
                    }
                    ui.label("Where Winds Meet: chọn wwm.exe trong Engine → Binaries → Win64r hoặc Win64rh.");
                });
                let games = self.games.as_ref().unwrap();
                let eng_loai = &mut self.eng_loai;
                egui::Grid::new("game")
                    .striped(true)
                    .num_columns(4)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        for (i, g) in games.iter().enumerate() {
                            let nguon = match g.nguon.as_str() {
                                "steam" => "Steam",
                                "epic" => "Epic",
                                "gog" => "GOG",
                                "xbox" => "Xbox",
                                "wwm" => "Tự phát hiện",
                                _ => "Tự thêm",
                            };
                            ui.label(RichText::new(&g.ten).strong());
                            ui.label(RichText::new(nguon).weak());
                            let la_cd = g.loai() == LoaiGame::CrimsonDesert;
                            let la_tr = loai_tr(g.loai());
                            let la_rdr2 = g.loai() == LoaiGame::Rdr2;
                            let la_eng = if la_cd || la_tr.is_some() || la_rdr2 {
                                None
                            } else {
                                *eng_loai
                                    .entry(g.thu_muc.clone())
                                    .or_insert_with(|| engine::loai_engine(&g.thu_muc))
                            };
                            let rieng: Option<&str> = None;
                            ui.horizontal(|ui| {
                                let chon = self.chon == Some(i);
                                if la_tr.is_some() {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Việt hóa Tomb Raider").strong(),
                                            )
                                            .selected(chon),
                                        )
                                        .clicked()
                                    {
                                        mo_tr = Some(i);
                                    }
                                } else if la_cd {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Việt hóa Crimson Desert").strong(),
                                            )
                                            .selected(chon),
                                        )
                                        .clicked()
                                    {
                                        mo_cd = Some(i);
                                    }
                                } else if la_rdr2 {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Việt hóa Red Dead Redemption 2")
                                                    .strong(),
                                            )
                                            .selected(chon),
                                        )
                                        .clicked()
                                    {
                                        mo_rdr2 = Some(i);
                                    }
                                } else if let Some(ten) = la_eng {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!("Việt hóa {ten}")).strong(),
                                            )
                                            .selected(chon),
                                        )
                                        .clicked()
                                    {
                                        mo_eng = Some(i);
                                    }
                                } else if ui
                                    .add(egui::Button::new("Dò file chữ").selected(chon))
                                    .clicked()
                                {
                                    mo = Some(i);
                                }
                                if g.nguon == "tay" && ui.small_button("Bỏ").clicked() {
                                    bo_tay = Some(g.thu_muc.clone());
                                }
                            });
                            match rieng {
                                Some(r) => {
                                    ui.label(RichText::new(r).small().color(Color32::YELLOW))
                                }
                                None => ui.label(
                                    RichText::new(g.thu_muc.display().to_string())
                                        .small()
                                        .weak(),
                                ),
                            };
                            ui.end_row();
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.button("+ Thêm game (chọn thư mục)").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_title("Chọn thư mục game")
                            .pick_folder()
                        {
                            if let Some(root) = tim_game::wwm_root(&p) {
                                tim_game::them_game_tay(&root, Some("Where Winds Meet"));
                            } else {
                                tim_game::them_game_tay(&p, None);
                            }
                            tim_lai = true;
                        }
                    }
                    if ui.button("Tìm lại").clicked() {
                        tim_lai = true;
                    }
                });
            });
        }
        if let Some(p) = bo_tay {
            tim_game::bo_game_tay(&p);
            tim_lai = true;
        }
        if tim_lai {
            self.tim_lai();
            self.chon = None;
            self.viec = None;
            self.cd = None;
            self.tr = None;
            self.rdr2 = None;
            self.eng = None;
            self.eng_loai.clear();
            return;
        }
        if let Some(i) = mo_cd {
            if !self.dang_ban() {
                self.tr = None;
                self.rdr2 = None;
                self.eng = None;
                self.mo_cd(i);
            }
        }
        if let Some(i) = mo_tr {
            if !self.dang_ban() {
                self.cd = None;
                self.rdr2 = None;
                self.eng = None;
                self.mo_tr(i);
            }
        }
        if let Some(i) = mo_rdr2 {
            if !self.dang_ban() {
                self.cd = None;
                self.tr = None;
                self.eng = None;
                self.mo_rdr2(i);
            }
        }
        if let Some(i) = mo_eng {
            if !self.dang_ban() {
                self.rdr2 = None;
                self.mo_eng(i, false);
            }
        }
        if let Some(i) = self.chon.filter(|_| self.eng_mo_lai) {
            self.eng_mo_lai = false;
            if !self.dang_ban() {
                self.mo_eng(i, true);
            }
        }
        if let Some(i) = mo {
            if !self.dang_ban() {
                self.cd = None;
                self.tr = None;
                self.rdr2 = None;
                self.eng = None;
                let g = &self.games.as_ref().unwrap()[i];
                self.chon = Some(i);
                let mut v = ViecFile::moi(&g.thu_muc, &g.ten);
                v.doc_chon();
                self.dung = v.viec.dung.clone();
                *self.dung_g.lock().unwrap() = self.dung.clone();
                self.viec = Some(Arc::new(Mutex::new(v)));
                *self.tt.lock().unwrap() = TienTrinh::default();
            }
        }

        if self.chon.is_none() {
            return;
        }
        if self.dang_ban() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        self.ve_tien_trinh(ui);
        if self.cd.is_some() {
            self.ve_cd(ui);
            return;
        }
        if self.tr.is_some() {
            self.ve_tr(ui);
            return;
        }
        if self.rdr2.is_some() {
            self.ve_rdr2(ui);
            return;
        }
        if self.eng.is_some() {
            self.ve_eng(ui);
            return;
        }
        let (Some(i), Some(viec)) = (self.chon, self.viec.clone()) else {
            return;
        };
        let ten_game = self.games.as_ref().unwrap()[i].ten.clone();
        let ban = self.dang_ban();

        let Ok(mut v) = viec.try_lock() else {
            ui.label(RichText::new(format!("{ten_game}: đang làm việc nền...")).weak());
            return;
        };
        self.ve_file(ui, &mut v, &ten_game, ban);
    }

    fn ve_tien_trinh(&mut self, ui: &mut egui::Ui) {
        {
            let t = self.tt.lock().unwrap();
            if t.viec.is_some() || !t.thong_bao.is_empty() {
                the(ui, "TIẾN TRÌNH", |ui| {
                    if t.viec.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(&t.thong_bao);
                        });
                        if t.tong > 0 {
                            ui.add(
                                egui::ProgressBar::new(t.xong as f32 / t.tong as f32)
                                    .text(format!("{}/{} câu • {:.3} USD", t.xong, t.tong, t.usd)),
                            );
                        }
                        if ui.button("■ Dừng").clicked() {
                            self.dung.store(true, Ordering::SeqCst);
                        }
                    } else {
                        ui.label(&t.thong_bao);
                    }
                });
            }
        }
    }

    fn ve_file(&mut self, ui: &mut egui::Ui, v: &mut ViecFile, ten_game: &str, ban: bool) {
        // ---- dò file ----
        let mut can_doc_lai = false;
        let mut quet = false;
        the(ui, &format!("DÒ FILE CHỮ – {ten_game}"), |ui| {
            match &v.kq_quet {
                None => {
                    ui.label("Chưa dò game này.");
                }
                Some(kq) => {
                    let engine = if kq.engine.is_empty() {
                        "không rõ".to_string()
                    } else {
                        kq.engine.clone()
                    };
                    ui.label(format!(
                        "Dò lúc {} • engine: {engine} • {} file chữ tìm thấy (đã xem {} file)",
                        kq.luc,
                        kq.file.len(),
                        kq.so_tep
                    ));
                    for g in &kq.goi {
                        ui.label(
                            RichText::new(format!(
                                "Chưa hỗ trợ: {} – {} file, {} MB",
                                g.loai,
                                g.so,
                                g.co >> 20
                            ))
                            .small()
                            .weak(),
                        );
                    }
                }
            }
            if ui
                .add_enabled(
                    !ban,
                    egui::Button::new(if v.kq_quet.is_some() {
                        "Dò lại"
                    } else {
                        "▶ Dò file chữ"
                    }),
                )
                .clicked()
            {
                quet = true;
            }
            let Some(kq) = v.kq_quet.clone() else { return };
            if kq.file.is_empty() {
                ui.label(RichText::new("Không thấy file chữ đọc được. Game dùng gói nén riêng – cần công cụ riêng cho game này.").color(Color32::YELLOW));
                return;
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("Chọn các file cần Việt hóa (đã chọn sẵn file tốt nhất):").small(),
            );
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .id_salt("ds_file")
                .show(ui, |ui| {
                    egui::Grid::new("file")
                        .striped(true)
                        .num_columns(5)
                        .spacing([10.0, 4.0])
                        .show(ui, |ui| {
                            for f in kq.file.iter().take(60) {
                                let mut co = v.chon.contains(&f.tuong_doi);
                                if ui
                                    .add_enabled(!ban, egui::Checkbox::without_text(&mut co))
                                    .changed()
                                {
                                    if co {
                                        v.chon.push(f.tuong_doi.clone());
                                    } else {
                                        v.chon.retain(|x| x != &f.tuong_doi);
                                    }
                                    can_doc_lai = true;
                                }
                                ui.label(&f.tuong_doi).on_hover_text(f.mau.join("\n\n"));
                                ui.label(RichText::new(do_file::ten_loai(&f.loai)).weak());
                                ui.label(format!("{} câu", f.so));
                                ui.label(
                                    RichText::new(format!("Anh {:.0}%", f.anh * 100.0)).weak(),
                                );
                                ui.end_row();
                            }
                        });
                });
        });
        if quet {
            self.chay("Đang dò file chữ", |v, bc| {
                let dung = v.viec.dung.clone();
                dung.store(false, Ordering::SeqCst);
                let kq = v.quet(&|s| bc.bao(s), &|| dung.load(Ordering::SeqCst));
                let n = kq.file.len();
                v.doc_chon();
                Ok(format!("Dò xong: {n} file chữ."))
            });
            return;
        }
        if can_doc_lai {
            v.luu_quet();
            v.doc_chon();
        }
        if v.chon.is_empty() {
            return;
        }

        // ---- dịch ----
        let (tong, da, con, ky_con) = v.thong_ke();
        let usd = v.viec.uoc_tinh_usd(ky_con);
        let mut lam: Option<&str> = None;
        the(ui, "DỊCH", |ui| {
            ui.label(format!(
                "{} file đã chọn • {tong} câu • đã dịch {da} • còn {con} câu ({ky_con} ký tự)",
                v.chon.len()
            ));
            if let Some(e) = &v.loi_doc {
                ui.label(RichText::new(format!("Lỗi đọc: {e}")).color(Color32::LIGHT_RED));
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
                    !ban,
                ) {
                    lam = Some("ai_sua");
                }
                ui.label("Giới hạn mỗi lần:");
                for g in [1.0, 2.0, 5.0] {
                    ui.selectable_value(&mut self.gioi_han, g, format!("{g:.0} USD"));
                }
            });
            if let Some(ly) = dich::claude::ly_do_khong_dung() {
                ui.label(RichText::new(ly).small().color(Color32::YELLOW));
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Tự dịch bằng Excel:").small());
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban, egui::Button::new("Xuất CSV ra Desktop"))
                    .clicked()
                {
                    lam = Some("xuat");
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Nạp file đã dịch..."))
                    .clicked()
                {
                    lam = Some("nap");
                }
            });
        });

        // ---- ghi vào game ----
        let da_ghi = v.da_ghi();
        the(ui, "GHI VÀO GAME", |ui| {
            crate::kieu::cong_tac(
                ui,
                &mut self.khong_dau,
                "Không dấu (game không có font tiếng Việt)",
            );
            ui.horizontal_wrapped(|ui| {
                if crate::kieu::nut_tien_do(
                    ui,
                    "viet_hoa",
                    "Ghi vào game",
                    "Đang ghi",
                    crate::kieu::TIM,
                    !ban && da > 0,
                ) {
                    lam = Some("ghi");
                }
                if !da_ghi.is_empty() {
                    if self.hoi_tra_lai {
                        ui.label(
                            RichText::new("Trả lại bản gốc cho mọi file đã ghi?")
                                .color(Color32::YELLOW),
                        );
                        if ui.button("Đồng ý").clicked() {
                            lam = Some("tra");
                            self.hoi_tra_lai = false;
                        }
                        if ui.button("Thôi").clicked() {
                            self.hoi_tra_lai = false;
                        }
                    } else if ui
                        .add_enabled(!ban, egui::Button::new("Trả lại bản gốc"))
                        .clicked()
                    {
                        self.hoi_tra_lai = true;
                    }
                }
            });
            ui.label(RichText::new("Lần đầu ghi sẽ sao lưu bản gốc; luôn dịch từ bản gốc nên ghi lại nhiều lần vẫn đúng.").small().weak());
            for (td, r) in &da_ghi {
                ui.label(
                    RichText::new(format!(
                        "Đã ghi {td}: {} câu lúc {}{}",
                        r.cau,
                        r.luc,
                        if r.khong_dau { " (không dấu)" } else { "" }
                    ))
                    .small(),
                );
            }
        });

        let khong_dau = self.khong_dau;
        let gioi_han = self.gioi_han;
        match lam {
            Some("ai_sua") => self.chay("AI local đang soát bản dịch", |v, bc| {
                let cap = v.viec.cau_nghi_van(400);
                let n = v.viec.ai_sua(cap, bc).map_err(|e| e.to_string())?;
                Ok(format!("AI đã sửa {n} câu dịch dở. Bấm lại để soát tiếp phần còn lại, rồi Ghi vào game."))
            }),
            Some("offline") => self.chay("Đang dịch offline", |v, bc| {
                let ds = v.viec.cau_can_dich(v.cac_cau().iter().map(String::as_str));
                let xong = v.viec.chay_offline(ds, bc).map_err(|e| e.to_string())?;
                Ok(if xong { "Dịch offline xong hết.".into() } else { format!("Chưa dịch hết: còn {} câu (đã thử lại, danh sách ở cau_chua_dich.txt trong thư mục dữ liệu game). Bấm dịch lần nữa để thử tiếp.", v.viec.loi) })
            }),
            Some("claude") => self.chay("Đang dịch bằng Claude", move |v, bc| {
                let ds = v.viec.cau_can_dich(v.cac_cau().iter().map(String::as_str));
                let xong = v.viec.chay_claude(ds, gioi_han, bc).map_err(|e| e.to_string())?;
                Ok(format!("{} • tốn {:.3} USD", if xong { "Dịch bằng Claude xong hết" } else { "Chưa dịch hết (bị dừng, chạm giới hạn USD hoặc còn câu hỏng, xem nhật ký) – bấm lại để dịch tiếp" }, v.viec.tien))
            }),
            Some("openai") => self.chay("Đang dịch bằng API OpenAI", move |v, bc| {
                let ds = v.viec.cau_can_dich(v.cac_cau().iter().map(String::as_str));
                let xong = v.viec.chay_openai(ds, bc).map_err(|e| e.to_string())?;
                Ok(if xong {
                    "Dịch bằng API xong hết.".into()
                } else {
                    format!(
                        "Chưa dịch hết: còn {} câu (bị dừng hoặc còn câu hỏng, xem nhật ký) – bấm lại để dịch tiếp",
                        v.viec.loi
                    )
                })
            }),
            Some("xuat") => self.chay("Đang xuất CSV", move |v, _| {
                let ten: String = v.ten_game.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
                let p = duong_dan::desktop().join(format!("TuDich_{ten}.csv"));
                let n = v.xuat_csv(&p).map_err(|e| e.to_string())?;
                Ok(format!("Đã xuất {n} câu ra {} – mở bằng Excel, điền cột Tiếng Việt rồi bấm Nạp file đã dịch.", p.display()))
            }),
            Some("nap") => {
                if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv", "tsv", "txt"]).set_directory(duong_dan::desktop()).pick_file() {
                    self.chay("Đang nạp CSV", move |v, _| {
                        let n = v.nap_csv(&p).map_err(|e| e.to_string())?;
                        Ok(format!("Đã nạp {n} câu đã dịch."))
                    });
                }
            }
            Some("ghi") => self.chay("Đang ghi vào game", move |v, bc| {
                let n = v.ghi_vao_game(khong_dau, &|s| bc.bao(s)).map_err(|e| e.to_string())?;
                Ok(format!("Đã ghi {n} câu tiếng Việt vào game. Vào game kiểm tra; không ổn thì bấm Trả lại bản gốc."))
            }),
            Some("tra") => self.chay("Đang trả lại bản gốc", |v, _| {
                let n = v.tra_lai().map_err(|e| e.to_string())?;
                Ok(format!("Đã trả lại bản gốc cho {n} file."))
            }),
            _ => {}
        }
    }
}
