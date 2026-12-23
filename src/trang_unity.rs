//! Trang "Game Unity": chọn thư mục game, nhận diện Mono / IL2CPP, cài / gỡ BepInEx + XUnity.AutoTranslator,
//! thu chữ lúc chơi (máy dịch tại chỗ), dịch bằng bộ nhớ dịch của app (Claude / offline),
//! ghi bản dịch `gốc=dịch` và chọn font Windows có dấu.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, RichText};

use crate::duong_dan;
use crate::kieu;
use crate::viet_hoa::unity::{self as u, CoSan, Kieu, MayChu, TuyChon, ViecUnity};
use crate::viet_hoa::viec_dich::BaoCao;

#[derive(Default)]
struct TinhHinh {
    dang_ban: bool,
    tien: Option<f32>,
    bao: String,
    loi: bool,
    /// cần nhận diện lại game (vừa cài / gỡ)
    nap_lai: bool,
}

struct Bao(Arc<Mutex<TinhHinh>>, egui::Context);

impl BaoCao for Bao {
    fn bao(&self, s: &str) {
        self.0.lock().unwrap().bao = s.to_string();
        self.1.request_repaint();
    }
    fn tien_do(&self, xong: usize, tong: usize, _usd: f64) {
        if tong > 0 {
            self.0.lock().unwrap().tien = Some(xong as f32 / tong as f32);
            self.1.request_repaint();
        }
    }
}

pub struct TrangUnity {
    tt: Arc<Mutex<TinhHinh>>,
    game: Option<Arc<Mutex<ViecUnity>>>,
    thu_muc: Option<PathBuf>,
    loi_nhan_dien: Option<String>,
    tc: TuyChon,
    may_chu: Option<MayChu>,
    gioi_han: f64,
    hoi_go: bool,
    ds_cu: Option<Vec<PathBuf>>,
    /// Danh sách game Unity tự tìm trên máy: (tên hiển thị, thư mục gốc chứa exe + *_Data)
    ds_tu_tim: Option<Vec<(String, PathBuf)>>,
    dang_tim: Arc<Mutex<Option<Vec<(String, PathBuf)>>>>,
    da_goi_tim: bool,
    /// (tổng câu đã thu, đã dịch, lúc đếm)
    tk: Option<(usize, usize, Instant)>,
}

impl Default for TrangUnity {
    fn default() -> Self {
        Self {
            tt: Arc::default(),
            game: None,
            thu_muc: None,
            loi_nhan_dien: None,
            tc: TuyChon::default(),
            may_chu: None,
            gioi_han: 1.0,
            hoi_go: false,
            ds_cu: None,
            ds_tu_tim: None,
            dang_tim: Arc::new(Mutex::new(None)),
            da_goi_tim: false,
            tk: None,
        }
    }
}

/// Dò đúng thư mục chứa `<tên>.exe` + `<tên>_Data` từ thư mục gốc `p` (tự đi sâu tối đa 2 cấp).
fn tim_thu_muc_unity(p: &Path, sau: usize) -> Option<PathBuf> {
    if u::nhan_dien(p).is_ok() {
        return Some(p.to_path_buf());
    }
    if sau >= 2 {
        return None;
    }
    for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
        let d = e.path();
        if !d.is_dir() {
            continue;
        }
        let ten = e.file_name().to_string_lossy().to_lowercase();
        if ten.ends_with("_data")
            || matches!(
                ten.as_str(),
                "bepinex" | "monobleedingedge" | "mono" | "il2cpp_data" | "_viet_hoa_goc"
            )
        {
            continue;
        }
        if let Some(thay) = tim_thu_muc_unity(&d, sau + 1) {
            return Some(thay);
        }
    }
    None
}

/// Quét toàn bộ game trên máy và lọc ra các game Unity (tự dò đúng thư mục exe + *_Data).
fn quet_game_unity() -> Vec<(String, PathBuf)> {
    let mut ra = Vec::new();
    let mut da_co: std::collections::HashSet<String> = std::collections::HashSet::new();
    for g in crate::viet_hoa::tim_game::tim_tat_ca() {
        if let Some(dir) = tim_thu_muc_unity(&g.thu_muc, 0) {
            let khoa = dir
                .to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase();
            if da_co.insert(khoa) {
                ra.push((g.ten, dir));
            }
        }
    }
    ra.sort_by_key(|(t, _)| t.to_lowercase());
    ra
}

fn file_ds() -> PathBuf {
    duong_dan::viet_hoa_game()
        .join("unity")
        .join("danh_sach.json")
}

fn doc_ds() -> Vec<PathBuf> {
    std::fs::read(file_ds())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn ten_thu_muc(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

fn chon_font(ui: &mut egui::Ui, id: &str, gia_tri: &mut String, khong: &str) -> bool {
    let truoc = gia_tri.clone();
    egui::ComboBox::from_id_salt(id)
        .selected_text(if gia_tri.is_empty() {
            khong.to_string()
        } else {
            gia_tri.clone()
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(gia_tri, String::new(), khong);
            for f in u::FONT_WINDOWS {
                ui.selectable_value(gia_tri, f.to_string(), f);
            }
        });
    *gia_tri != truoc
}

impl TrangUnity {
    fn dang_ban(&self) -> bool {
        self.tt.lock().unwrap().dang_ban
    }

    fn mo(&mut self, p: PathBuf) {
        self.may_chu = None;
        self.game = None;
        self.tk = None;
        self.hoi_go = false;
        let dich = tim_thu_muc_unity(&p, 0).unwrap_or(p);
        self.thu_muc = Some(dich.clone());
        match u::nhan_dien(&dich) {
            Ok(g) => {
                self.loi_nhan_dien = None;
                self.tc = u::doc_tuy_chon(&g.thu_muc);
                self.game = Some(Arc::new(Mutex::new(ViecUnity::moi(g))));
                let mut ds = doc_ds();
                ds.retain(|x| x != &dich);
                ds.insert(0, dich);
                ds.truncate(12);
                if let Ok(b) = serde_json::to_vec_pretty(&ds) {
                    let _ = duong_dan::ghi_file(&file_ds(), &b);
                }
                self.ds_cu = Some(ds);
            }
            Err(e) => self.loi_nhan_dien = Some(e.to_string()),
        }
    }

    /// Chạy việc nền trên game đang mở.
    fn nen(
        &self,
        ctx: &egui::Context,
        bao_dau: &str,
        f: impl FnOnce(&mut ViecUnity, &Bao) -> anyhow::Result<String> + Send + 'static,
    ) {
        let Some(g) = self.game.clone() else { return };
        *self.tt.lock().unwrap() = TinhHinh {
            dang_ban: true,
            bao: bao_dau.into(),
            ..Default::default()
        };
        let (tt, ctx) = (self.tt.clone(), ctx.clone());
        std::thread::spawn(move || {
            let bc = Bao(tt.clone(), ctx.clone());
            let kq = {
                let mut v = g.lock().unwrap_or_else(|e| e.into_inner());
                f(&mut v, &bc)
            };
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            t.tien = None;
            t.nap_lai = true;
            match kq {
                Ok(s) => {
                    t.loi = false;
                    t.bao = s;
                }
                Err(e) => {
                    t.loi = true;
                    t.bao = format!("Lỗi: {e:#}");
                }
            }
            duong_dan::nhat_ky(&format!("Game Unity: {}", t.bao));
            ctx.request_repaint();
        });
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        if self.ds_cu.is_none() {
            self.ds_cu = Some(doc_ds());
        }
        if let Some(ds) = self.dang_tim.lock().unwrap().take() {
            self.ds_tu_tim = Some(ds);
        }
        if !self.da_goi_tim {
            self.da_goi_tim = true;
            let o = self.dang_tim.clone();
            let c = ui.ctx().clone();
            std::thread::spawn(move || {
                *o.lock().unwrap() = Some(quet_game_unity());
                c.request_repaint();
            });
        }
        if std::mem::take(&mut self.tt.lock().unwrap().nap_lai) {
            // nhận diện lại (trạng thái BepInEx / XUnity đổi sau khi cài / gỡ), giữ máy dịch tại chỗ
            if let Some(p) = self.thu_muc.clone() {
                if let Ok(g) = u::nhan_dien(&p) {
                    if let Some(o) = &self.game {
                        if let Ok(mut v) = o.try_lock() {
                            v.game = g;
                        }
                    }
                }
            }
            self.tk = None;
        }
        let ban = self.dang_ban();
        let ctx = ui.ctx().clone();

        kieu::khoi(ui, "GAME UNITY", |ui| {
            ui.label("Việt hóa game làm bằng Unity qua BepInEx + XUnity.AutoTranslator: không sửa file dữ liệu của game, chỉ thêm bộ nạp mod vào thư mục game (có sao lưu, Gỡ là trả lại như cũ).");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Game Unity trên máy:");
                match &self.ds_tu_tim {
                    None => {
                        ui.label(RichText::new("Đang quét game Unity...").weak());
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    Some(ds) => {
                        let ds = ds.clone();
                        let hien = self
                            .thu_muc
                            .as_ref()
                            .and_then(|tm| ds.iter().find(|(_, p)| p == tm).map(|(t, _)| t.clone()))
                            .unwrap_or_else(|| {
                                if ds.is_empty() {
                                    "không thấy game Unity tự động".into()
                                } else {
                                    format!("chọn game ({} game tìm thấy)...", ds.len())
                                }
                            });
                        ui.add_enabled_ui(!ban && !ds.is_empty(), |ui| {
                            egui::ComboBox::from_id_salt("unity_tu_tim")
                                .selected_text(hien)
                                .width(340.0)
                                .show_ui(ui, |ui| {
                                    for (ten, dir) in &ds {
                                        let chon = self.thu_muc.as_ref() == Some(dir);
                                        if ui
                                            .selectable_label(chon, ten)
                                            .on_hover_text(dir.display().to_string())
                                            .clicked()
                                        {
                                            self.mo(dir.clone());
                                        }
                                    }
                                });
                        });
                    }
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Quét lại"))
                    .on_hover_text("Tìm lại các game Unity cài trên máy (Steam, Epic, Xbox, thư mục đã thêm)")
                    .clicked()
                {
                    self.ds_tu_tim = None;
                    let o = self.dang_tim.clone();
                    let c = ctx.clone();
                    std::thread::spawn(move || {
                        *o.lock().unwrap() = Some(quet_game_unity());
                        c.request_repaint();
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban, egui::Button::new("Chọn thư mục game..."))
                    .on_hover_text("Chọn thư mục game Unity (app tự dò thư mục con chứa file .exe và *_Data)")
                    .clicked()
                {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.mo(p);
                    }
                }
                let ds = self.ds_cu.clone().unwrap_or_default();
                for p in ds.iter().take(6) {
                    let chon = self.thu_muc.as_ref() == Some(p);
                    if kieu::chip(ui, chon, &ten_thu_muc(p))
                        .on_hover_text(p.display().to_string())
                        .clicked()
                        && !chon
                        && !ban
                    {
                        self.mo(p.clone());
                    }
                }
            });
            if let Some(e) = &self.loi_nhan_dien {
                ui.label(RichText::new(e).color(kieu::LOI_CHU));
            }
            let Some(o) = self.game.clone() else { return };
            let Ok(v) = o.try_lock() else {
                ui.label(RichText::new("Đang làm việc nền...").weak());
                return;
            };
            let g = &v.game;
            ui.add_space(4.0);
            ui.label(kieu::dam(format!("{}  •  {}", g.ten(), g.mo_ta())));
            ui.label(
                RichText::new(g.thu_muc.display().to_string())
                    .small()
                    .weak(),
            );
            let da_cai = v.da_cai();
            let (chu, mau) = match (&g.co_san, da_cai) {
                (_, true) => ("Đã cài bằng app (BepInEx + XUnity).".to_string(), kieu::OK),
                (CoSan::Khong, _) => ("Chưa có BepInEx – bấm Cài ở dưới.".to_string(), kieu::VANG),
                (CoSan::BepInEx5, _) | (CoSan::BepInEx6Il2cpp, _) => (
                    format!(
                        "Game đã có BepInEx{}. App chỉ thêm phần còn thiếu, không đụng mod sẵn có.",
                        if g.co_xunity { " và XUnity" } else { "" }
                    ),
                    kieu::OK,
                ),
                (CoSan::BepInExKhac, _) => (
                    "Game có bộ BepInEx khác loại – app không cài đè.".to_string(),
                    kieu::LOI_CHU,
                ),
                (CoSan::MelonLoader, _) => (
                    "Game dùng MelonLoader – app không cài BepInEx để tránh xung đột.".to_string(),
                    kieu::LOI_CHU,
                ),
            };
            ui.label(RichText::new(chu).color(mau));
            if let Some(ac) = &g.chong_gian_lan {
                ui.label(RichText::new(format!("Có {ac} (chống gian lận): game online có thể chặn / khóa tài khoản khi có mod – app không cài.")).color(kieu::LOI_CHU));
            }
            if g.kieu == Kieu::Il2cpp && g.unity_moi() && !da_cai {
                ui.label(RichText::new("Unity 2023 / Unity 6 + IL2CPP: BepInEx 6 pre.2 có thể chưa chạy được. Nếu game không lên, Gỡ rồi cài bằng bản BepInEx BE mới (builds.bepinex.dev, file BepInEx-Unity.IL2CPP-win-x64-…zip) qua nút \"Cài bằng zip BepInEx khác...\".").color(kieu::VANG));
            }
        });

        let Some(o) = self.game.clone() else { return };
        let Ok(v) = o.try_lock() else { return };
        let g = v.game.clone();
        let da_cai = v.da_cai();
        let bo_nho = v.viec.bo_nho.clone();
        let dung = v.viec.dung.clone();
        let tm = v.tm.clone();
        if self
            .tk
            .as_ref()
            .is_none_or(|t| t.2.elapsed().as_secs() >= 3)
            && !ban
        {
            let (a, b) = v.thong_ke();
            self.tk = Some((a, b, Instant::now()));
        }
        drop(v);
        let mut lam: Option<&str> = None;

        ui.add_space(8.0);
        kieu::khoi(ui, "CÀI VÀO GAME", |ui| {
            let be = u::goi_bepinex(&g);
            let xu = u::goi_xunity(&g);
            ui.label(format!(
                "Sẽ cài: {} (giấy phép {}) + {} (giấy phép {}), tải từ GitHub chính chủ, kiểm SHA-256. Tải khoảng {:.1} MB, chỉ tải một lần.",
                be.phien_ban,
                be.giay_phep,
                xu.phien_ban,
                xu.giay_phep,
                (be.kich + xu.kich) as f64 / 1_048_576.0
            ));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                kieu::cong_tac_nho(
                    ui,
                    &mut self.tc.dich_truc_tiep,
                    "Dịch trực tiếp khi chơi (app phải đang mở)",
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Font chữ thường (UGUI):");
                chon_font(
                    ui,
                    "unity_font_ugui",
                    &mut self.tc.font_ugui,
                    "Giữ font của game",
                );
                ui.label("Font bù dấu cho TextMeshPro:");
                chon_font(ui, "unity_font_tmp", &mut self.tc.font_tmp, "Không");
            });
            ui.label(RichText::new("Font lấy từ Windows (đủ dấu tiếng Việt). Chữ bị mất dấu / ô vuông: chọn Arial cho cả hai. Chữ tràn khung: thử Tahoma hoặc Segoe UI.").small().weak());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let co_the = !ban && !da_cai && g.chong_gian_lan.is_none() && matches!(g.co_san, CoSan::Khong | CoSan::BepInEx5 | CoSan::BepInEx6Il2cpp);
                if ui.add_enabled(co_the, egui::Button::new("Cài BepInEx + XUnity")).clicked() {
                    lam = Some("cai");
                }
                if g.kieu == Kieu::Il2cpp && g.co_san == CoSan::Khong && ui.add_enabled(co_the, egui::Button::new("Cài bằng zip BepInEx khác...")).on_hover_text("Chọn file BepInEx-Unity.IL2CPP-win-…zip bạn đã tải (bản BE mới hơn cho Unity mới)").clicked() {
                    lam = Some("cai_zip");
                }
                if da_cai && ui.add_enabled(!ban, egui::Button::new("Lưu font / chế độ dịch")).clicked() {
                    lam = Some("cau_hinh");
                }
                if da_cai && kieu::pill_nguy_hiem(ui, "Gỡ khỏi game", !ban).clicked() {
                    self.hoi_go = true;
                }
                if ui.button("Mở thư mục game").clicked() {
                    duong_dan::mo_explorer(&g.thu_muc);
                }
            });
            if self.hoi_go {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Gỡ BepInEx / XUnity app đã cài và trả lại file gốc? (Tắt game trước. Bản dịch vẫn giữ trong app.)").color(kieu::VANG));
                    if ui.button("Gỡ").clicked() {
                        lam = Some("go");
                        self.hoi_go = false;
                    }
                    if ui.button("Thôi").clicked() {
                        self.hoi_go = false;
                    }
                });
            }
        });

        ui.add_space(8.0);
        kieu::khoi(ui, "BẢN DỊCH", |ui| {
            ui.label("Cách làm: 1) Bật máy dịch tại chỗ rồi mở game, đi qua menu và vài màn chơi để thu chữ.  2) Tắt game, bấm Dịch bằng Claude (kỹ) hoặc Dịch offline.  3) Bấm Ghi bản dịch vào game rồi mở lại game (hoặc Alt+R trong game để nạp lại).");
            ui.add_space(4.0);
            if let Some((tong, da, _)) = self.tk {
                ui.label(kieu::dam(format!(
                    "Đã thu {tong} câu • đã dịch {da} • còn {}",
                    tong.saturating_sub(da)
                )));
            }
            ui.horizontal_wrapped(|ui| {
                match &self.may_chu {
                    Some(m) => {
                        ui.label(RichText::new(format!(
                            "● Máy dịch tại chỗ đang chạy (cổng {}) • game hỏi {} lần • câu mới {}",
                            u::CONG,
                            m.so_hoi.load(std::sync::atomic::Ordering::Relaxed),
                            m.so_moi.load(std::sync::atomic::Ordering::Relaxed)
                        )).color(kieu::OK));
                        if ui.button("Tắt máy dịch tại chỗ").clicked() {
                            self.may_chu = None;
                            self.tk = None;
                        }
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                    }
                    None => {
                        if ui.add_enabled(da_cai && self.tc.dich_truc_tiep, egui::Button::new("Bật máy dịch tại chỗ"))
                            .on_hover_text("Game hỏi câu nào thì trả bản dịch đã có (bộ nhớ dịch / dịch offline), câu mới được ghi lại để dịch kỹ sau. Câu chưa dịch được thì giữ tiếng Anh.")
                            .clicked()
                        {
                            match u::bat_may_chu(tm.clone(), bo_nho.clone()) {
                                Ok(m) => {
                                    crate::dich::offline::nap_san();
                                    self.may_chu = Some(m);
                                }
                                Err(e) => {
                                    let mut t = self.tt.lock().unwrap();
                                    t.loi = true;
                                    t.bao = format!("Lỗi: {e:#}");
                                }
                            }
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban, egui::Button::new("Dịch bằng Claude"))
                    .clicked()
                {
                    lam = Some("claude");
                }
                ui.label("giới hạn");
                ui.add(
                    egui::DragValue::new(&mut self.gioi_han)
                        .range(0.1..=20.0)
                        .speed(0.1)
                        .suffix(" USD"),
                );
                if ui
                    .add_enabled(!ban, egui::Button::new("Dịch offline"))
                    .clicked()
                {
                    lam = Some("offline");
                }
                if ban && ui.button("Dừng").clicked() {
                    dung.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban && da_cai, egui::Button::new("Ghi bản dịch vào game"))
                    .clicked()
                {
                    lam = Some("ghi");
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Nạp file dịch .txt..."))
                    .on_hover_text(
                        "Nạp bản dịch kiểu XUnity (gốc=dịch) có sẵn vào bộ nhớ dịch của game này",
                    )
                    .clicked()
                {
                    lam = Some("nap");
                }
                if ui
                    .add_enabled(
                        !ban,
                        egui::Button::new("Quét & nạp toàn bộ chữ (UnityPy)")
                            .fill(kieu::XANH_BIEN),
                    )
                    .on_hover_text(
                        "Đọc toàn bộ TextAsset & MonoBehaviour (I2 Localization, Unity Localization...) rồi nạp thẳng vào hàng chờ dịch 1 lần – không cần chơi từng cảnh",
                    )
                    .clicked()
                {
                    lam = Some("unitypy_nap");
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Trích TextAsset ra thư mục..."))
                    .on_hover_text(
                        "Trích các file chữ (JSON/TXT/CSV) từ tài nguyên Unity ra thư mục riêng để tự xem hoặc dịch ngoài",
                    )
                    .clicked()
                {
                    lam = Some("unitypy");
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Kiểm tra lỗi dịch (QA)"))
                    .on_hover_text("Quét nhanh lỗi lệch biến {0}/%s, lệch thẻ <color>/<b>, câu chưa dịch trước khi ghi vào game")
                    .clicked()
                {
                    lam = Some("qa");
                }
                if ui
                    .button("Mở thư mục dữ liệu")
                    .on_hover_text("Bộ nhớ dịch, chữ đã thu, bản sao lưu của game này")
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&tm);
                    duong_dan::mo_explorer(&tm);
                }
            });
        });

        {
            let t = self.tt.lock().unwrap();
            if !t.bao.is_empty() {
                ui.add_space(6.0);
                if let Some(p) = t.tien {
                    kieu::thanh_nho(ui, Some(p), kieu::XANH);
                }
                ui.label(RichText::new(&t.bao).color(if t.loi {
                    kieu::LOI_CHU
                } else {
                    kieu::CHU_PHU
                }));
            }
        }

        let tc = self.tc.clone();
        let gioi_han = self.gioi_han;
        match lam {
            Some("cai") | Some("cai_zip") => {
                let zip = if lam == Some("cai_zip") {
                    match rfd::FileDialog::new().add_filter("zip", &["zip"]).pick_file() {
                        Some(p) => Some(p),
                        None => return,
                    }
                } else {
                    None
                };
                self.nen(&ctx, "Đang cài...", move |v, bc| {
                    let tien = |a: u64, b: u64| bc.tien_do(a as usize, b as usize, 0.0);
                    u::cai(&v.game, &tc, zip.as_deref(), &|s| bc.bao(s), &tien)
                });
            }
            Some("cau_hinh") => self.nen(&ctx, "Đang lưu cấu hình...", move |v, _| {
                u::ghi_cau_hinh(&v.game, &tc)?;
                Ok("Đã lưu font / chế độ dịch vào cấu hình XUnity. Mở lại game để áp dụng.".into())
            }),
            Some("go") => {
                self.may_chu = None;
                self.nen(&ctx, "Đang gỡ...", |v, _| u::go(&v.game.thu_muc));
            }
            Some("claude") => self.nen(&ctx, "Đang dịch bằng Claude", move |v, bc| {
                let ds = v.viec.cau_can_dich(v.cac_cau().iter().map(String::as_str));
                if ds.is_empty() {
                    return Ok("Không còn câu nào cần dịch (hoặc chưa thu được chữ: bật máy dịch tại chỗ rồi chơi game).".into());
                }
                let xong = v.viec.chay_claude(ds, gioi_han, bc)?;
                Ok(format!(
                    "{} • tốn {:.3} USD. Bấm Ghi bản dịch vào game.",
                    if xong { "Dịch bằng Claude xong hết" } else { "Chưa dịch hết (bị dừng / chạm giới hạn USD / còn câu hỏng) – bấm lại để dịch tiếp" },
                    v.viec.tien
                ))
            }),
            Some("offline") => self.nen(&ctx, "Đang dịch offline", |v, bc| {
                let ds = v.viec.cau_can_dich(v.cac_cau().iter().map(String::as_str));
                if ds.is_empty() {
                    return Ok("Không còn câu nào cần dịch.".into());
                }
                let xong = v.viec.chay_offline(ds, bc)?;
                Ok(if xong {
                    "Dịch offline xong hết. Bấm Ghi bản dịch vào game.".into()
                } else {
                    format!("Chưa dịch hết: còn {} câu. Bấm dịch lần nữa để thử tiếp.", v.viec.loi)
                })
            }),
            Some("ghi") => self.nen(&ctx, "Đang ghi bản dịch...", |v, _| {
                let n = v.ghi_vao_game()?;
                Ok(format!("Đã ghi {n} câu vào BepInEx\\Translation\\vi\\Text\\VietHoa.txt. Mở lại game (hoặc Alt+R trong game) để thấy."))
            }),
            Some("nap") => {
                if let Some(p) = rfd::FileDialog::new().add_filter("Bản dịch XUnity", &["txt"]).pick_file() {
                    self.nen(&ctx, "Đang nạp...", move |v, _| {
                        let n = v.nap_file(&p)?;
                        Ok(format!("Đã nạp {n} câu vào bộ nhớ dịch."))
                    });
                }
            }
            Some("unitypy_nap") => {
                self.nen(&ctx, "Đang quét & nạp chữ Unity (UnityPy)...", move |v, bc| {
                    let (kq, them) = v.trich_va_nap_unitypy(&|s| bc.bao(s))?;
                    Ok(format!(
                        "Xong: quét {} TextAsset + {} MonoBehaviour, gom {} câu → đã nạp thêm {} câu mới vào hàng chờ dịch! Bấm \"Dịch offline\" hoặc \"Dịch bằng Claude\" ngay.",
                        kq.so_file, kq.so_mono, kq.so_cau, them
                    ))
                });
            }
            Some("unitypy") => {
                if let Some(ra) = crate::duong_dan::chon_thu_muc_xuat(
                    "Chọn thư mục chứa TextAsset trích từ UnityPy (ổ D: / E:)",
                    None,
                    true,
                    "Trích TextAsset (UnityPy)",
                ) {
                    self.nen(&ctx, "Đang trích TextAsset (UnityPy)...", move |v, bc| {
                        let kq = u::trich_unitypy(&v.game.thu_muc, &ra, &|s| bc.bao(s))?;
                        Ok(format!(
                            "Đã trích {} file TextAsset + {} MonoBehaviour ({} câu) vào {}.",
                            kq.so_file,
                            kq.so_mono,
                            kq.so_cau,
                            ra.display()
                        ))
                    });
                }
            }
            Some("qa") => self.nen(&ctx, "Đang kiểm tra chất lượng bản dịch (QA)...", |v, _| {
                let bn = v
                    .viec
                    .bo_nho
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let bc = viet_hoa_core::kiem_tra_dich::kiem_tra(
                    bn.iter().map(|(k, v)| (k.as_str(), v.as_str())),
                );
                Ok(bc.tom_tat())
            }),
            _ => {}
        }
    }
}
