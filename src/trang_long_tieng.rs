//! Trang Lồng tiếng (game bất kỳ có file thoại rời wav / ogg / mp3 / flac / opus):
//! quét âm thanh → ghép chữ (+ dịch câu thiếu) → chọn giọng từng người → lồng tiếng → cài / gỡ.
//! Crimson Desert và Tomb Raider có lồng tiếng riêng trong mục Làm tự động / Việt hóa game.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use crate::viet_hoa::do_file::ViecFile;
use crate::viet_hoa::tim_game::{self, Game};
use crate::viet_hoa::tomb_raider::thu_muc_lam_viec;
use crate::viet_hoa::viec_dich::BaoCao;
use crate::viet_hoa::{clone_giong, long_tieng_chung as lt};
use crate::{dich, duong_dan};

#[derive(Default)]
struct Tt {
    dang_ban: bool,
    thong_bao: String,
    loi: bool,
    tien: f32,
    clips: Vec<lt::Clip>,
    gan_moi: Option<HashMap<String, String>>,
}

struct Bao(Arc<Mutex<Tt>>);

impl BaoCao for Bao {
    fn bao(&self, s: &str) {
        self.0.lock().unwrap().thong_bao = s.to_string();
    }
    fn tien_do(&self, xong: usize, tong: usize, _usd: f64) {
        self.0.lock().unwrap().tien = if tong > 0 {
            xong as f32 / tong as f32
        } else {
            0.0
        };
    }
}

pub struct TrangLongTieng {
    games: Option<Vec<Game>>,
    dang_tim: Arc<Mutex<Option<Vec<Game>>>>,
    da_goi: bool,
    chon: Option<usize>,
    chon_cu: Option<usize>,
    tt: Arc<Mutex<Tt>>,
    dung: Arc<AtomicBool>,
    gan: HashMap<String, String>,
    kho: Vec<String>,
    kho_so: usize,
    them: crate::them_giong::ThemGiong,
    bang_giong: crate::chon_giong::BangChonGiong,
    nguoi_dang_chon: Option<String>,
    mo_bang_nguoi: bool,
    tim_nguoi: String,
    /// 0 = ưu tiên có câu Việt (nếu có), 1 = tất cả, 2 = chưa gán giọng
    loc_nguoi: u8,
    am_db: f64,
}

impl Default for TrangLongTieng {
    fn default() -> Self {
        Self {
            games: None,
            dang_tim: Arc::new(Mutex::new(None)),
            da_goi: false,
            chon: None,
            chon_cu: None,
            tt: Arc::new(Mutex::new(Tt::default())),
            dung: Arc::new(AtomicBool::new(false)),
            gan: HashMap::new(),
            kho: clone_giong::liet_ke(),
            kho_so: 0,
            them: Default::default(),
            bang_giong: Default::default(),
            nguoi_dang_chon: None,
            mo_bang_nguoi: false,
            tim_nguoi: String::new(),
            loc_nguoi: 0,
            am_db: crate::am_luong::doc(crate::am_luong::Loai::Game),
        }
    }
}

fn lv_cua(g: &Game) -> PathBuf {
    lt::thu_muc_lv(&thu_muc_lam_viec(&g.thu_muc), &g.ten)
}

fn luu(lv: &std::path::Path, clips: &[lt::Clip]) {
    let _ = std::fs::create_dir_all(lv);
    if let Ok(b) = serde_json::to_vec(clips) {
        let _ = duong_dan::ghi_file(&lv.join("clips.json"), &b);
    }
}

fn the(ui: &mut egui::Ui, tieu_de: &str, noi: impl FnOnce(&mut egui::Ui)) {
    crate::kieu::khoi(ui, tieu_de, noi);
}

impl TrangLongTieng {
    pub fn dang_ky_tt(&self) {
        let t = self.tt.clone();
        crate::tien_trinh::dang_ky(
            "long_tieng",
            crate::tien_trinh::co_dinh(self.dung.clone()),
            move || {
                let g = t.lock().unwrap();
                crate::tien_trinh::Anh {
                    dang_ban: g.dang_ban,
                    ten: "Lồng tiếng".into(),
                    thong_bao: g.thong_bao.clone(),
                    tien: (g.tien > 0.0).then_some(g.tien),
                    loi: g.loi,
                }
            },
        );
    }

    /// Chạy việc nền; `viec` trả thông báo kết quả.
    fn nen(
        &self,
        ten: &str,
        viec: impl FnOnce(&Arc<Mutex<Tt>>, &Arc<AtomicBool>) -> anyhow::Result<String> + Send + 'static,
    ) {
        {
            let mut t = self.tt.lock().unwrap();
            if t.dang_ban {
                return;
            }
            t.dang_ban = true;
            t.loi = false;
            t.tien = 0.0;
            t.thong_bao = format!("{ten}...");
        }
        self.dung.store(false, Ordering::SeqCst);
        let (tt, dung) = (self.tt.clone(), self.dung.clone());
        std::thread::spawn(move || {
            let _thuc = duong_dan::GiuMayThuc::moi();
            let kq = viec(&tt, &dung);
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            match kq {
                Ok(s) => t.thong_bao = s,
                Err(e) => (t.thong_bao, t.loi) = (format!("Không làm được: {e}"), true),
            }
        });
    }

    fn doi_game(&mut self, g: &Game) {
        let lv = lv_cua(g);
        let clips: Vec<lt::Clip> = std::fs::read(lv.join("clips.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        self.gan = std::fs::read(lv.join("gan.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut t = self.tt.lock().unwrap();
        t.thong_bao = if clips.is_empty() {
            String::new()
        } else {
            format!("Đã nhớ {} file âm thanh từ lần trước.", clips.len())
        };
        t.clips = clips;
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        ui.heading("Lồng tiếng");
        ui.label("Game có file thoại rời (wav / ogg / mp3 / flac / opus): quét > ghép chữ đã dịch > chọn giọng > lồng tiếng > cài (có sao lưu, gỡ được). Crimson Desert, Tomb Raider: dùng mục Làm tự động / Việt hóa game. Game đóng thoại trong gói riêng (Wwise, FSB, .bank...) cần công cụ riêng.");
        ui.add_space(6.0);
        if self.games.is_none() {
            if let Some(g) = self.dang_tim.lock().unwrap().take() {
                self.games = Some(g);
            } else {
                if !self.da_goi {
                    self.da_goi = true;
                    let o = self.dang_tim.clone();
                    std::thread::spawn(move || *o.lock().unwrap() = Some(tim_game::tim_tat_ca()));
                }
                ui.label("Đang tìm game trên máy...");
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
        }
        let (ban, tb, loi, tien, so_clip) = {
            let t = self.tt.lock().unwrap();
            (
                t.dang_ban,
                t.thong_bao.clone(),
                t.loi,
                t.tien,
                t.clips.len(),
            )
        };
        if ban {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        let games = self.games.clone().unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            ui.label("Game:");
            let ten = self
                .chon
                .and_then(|i| games.get(i))
                .map(|g| g.ten.clone())
                .unwrap_or_else(|| "chọn game...".into());
            ui.add_enabled_ui(!ban, |ui| {
                egui::ComboBox::from_id_salt("lt_game")
                    .selected_text(ten)
                    .width(420.0)
                    .show_ui(ui, |ui| {
                        for (i, g) in games.iter().enumerate() {
                            ui.selectable_value(&mut self.chon, Some(i), &g.ten);
                        }
                    });
            });
        });
        if self.chon != self.chon_cu {
            self.chon_cu = self.chon;
            if let Some(g) = self.chon.and_then(|i| games.get(i)) {
                self.doi_game(g);
            }
        }
        let Some(g) = self.chon.and_then(|i| games.get(i)).cloned() else {
            return;
        };
        let lv = lv_cua(&g);

        the(ui, "1. QUÉT FILE ÂM THANH", |ui| {
            ui.horizontal(|ui| {
                if crate::kieu::nut_tien_do(ui, "long_tieng", "Quét file âm thanh", "Đang quét", crate::kieu::XANH_BIEN, !ban) {
                    let (dir, lv2) = (g.thu_muc.clone(), lv.clone());
                    self.nen("Đang quét file âm thanh", move |tt, dung| {
                        let t2 = tt.clone();
                        let mut clips = lt::quet(&dir, &move |s| t2.lock().unwrap().thong_bao = s.to_string(), dung);
                        let mut tu_pak = false;
                        if clips.is_empty() && crate::viet_hoa::unreal::nhan_dang(&dir).is_some() {
                            let t3 = tt.clone();
                            match lt::quet_unreal_pak(
                                &dir,
                                &lv2,
                                &move |s| t3.lock().unwrap().thong_bao = s.to_string(),
                                dung,
                            )? {
                                lt::KetQuaQuetPak::Co(ds) => {
                                    clips = ds;
                                    tu_pak = true;
                                }
                                lt::KetQuaQuetPak::KhongCo {
                                    so_pak,
                                    tong_file,
                                    so_bnk,
                                    so_uexp_am,
                                    vi_du,
                                    pak_loi,
                                } => {
                                    let mut ct = Vec::new();
                                    if so_uexp_am > 0 {
                                        ct.push(format!("{so_uexp_am} file SoundWave (.uexp)"));
                                    }
                                    if so_bnk > 0 {
                                        ct.push(format!("{so_bnk} gói Wwise (.bnk)"));
                                    }
                                    let mo_ta = if ct.is_empty() {
                                        "không thấy file thoại .wav/.ogg/.wem/.uexp/.bnk".to_string()
                                    } else {
                                        format!("phát hiện {}", ct.join(" và "))
                                    };
                                    let vd = if vi_du.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" (vd: {})", vi_du.join(", "))
                                    };
                                    let loi_p = if pak_loi.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" | pak lỗi: {}", pak_loi.join("; "))
                                    };
                                    anyhow::bail!(
                                        "Đã quét {so_pak} gói .pak ({tong_file} file): không có file .wav/.ogg/.wem rời để lồng tiếng trực tiếp; {mo_ta}{vd}{loi_p}."
                                    );
                                }
                            }
                        }
                        if clips.is_empty() {
                            let goi = lt::dem_goi_am_thanh(&dir);
                            if goi.is_empty() {
                                anyhow::bail!("không thấy file âm thanh rời nào trong thư mục game (wav/ogg/mp3/flac/opus). Thoại có thể nằm trong gói .pak/.arc riêng, mục này chưa đọc được");
                            }
                            let ds: Vec<String> = goi.iter().map(|(x, n)| format!(".{x} ×{n}")).collect();
                            anyhow::bail!("game này đóng âm thanh trong gói riêng ({}), không có file rời – mục này chưa làm được cho loại gói đó", ds.join(", "));
                        }
                        luu(&lv2, &clips);
                        let n = clips.len();
                        let gio: f64 = clips.iter().map(|c| c.giay).sum::<f64>() / 3600.0;
                        let ng: std::collections::HashSet<&str> = clips.iter().map(|c| c.nguoi.as_str()).collect();
                        let nguon = if tu_pak { " trong gói .pak" } else { "" };
                        let msg = format!("Có {n} file âm thanh{nguon} ({gio:.1} giờ), {} nhóm người nói.", ng.len());
                        tt.lock().unwrap().clips = clips;
                        Ok(msg)
                    });
                }
                ui.label(format!("{so_clip} file đã quét"));
                if !crate::viet_hoa::vgmstream::co_san() {
                    if ui
                        .add_enabled(
                            !ban,
                            egui::Button::new("Tải vgmstream-cli (.fsb/.acb/.wem/.bnk)"),
                        )
                        .on_hover_text("Tải vgmstream-cli từ GitHub vào cong_cu\\vgmstream để giải mã & nghe thử hầu hết định dạng âm thanh game")
                        .clicked()
                    {
                        self.nen("Đang tải vgmstream-cli", move |tt, _| {
                            let t2 = tt.clone();
                            let exe = crate::viet_hoa::vgmstream::tai(&move |s| {
                                t2.lock().unwrap().thong_bao = s.to_string();
                            })?;
                            Ok(format!("Đã tải xong vgmstream-cli tại {}.", exe.display()))
                        });
                    }
                } else {
                    ui.label(RichText::new("vgmstream-cli: sẵn sàng").small().color(crate::kieu::XANH));
                }
            });
        });

        the(ui, "2. GHÉP CHỮ ĐÃ DỊCH", |ui| {
            let co_ghep = self
                .tt
                .lock()
                .unwrap()
                .clips
                .iter()
                .filter(|c| c.vi.is_some())
                .count();
            ui.label(format!("{co_ghep} file đã có câu tiếng Việt"));
            ui.horizontal_wrapped(|ui| {
                if crate::kieu::nut_tien_do(ui, "long_tieng", "Ghép chữ + dịch câu còn thiếu (offline)", "Đang ghép", crate::kieu::TIM, !ban && so_clip > 0) {
                    let (dir, ten, lv2) = (g.thu_muc.clone(), g.ten.clone(), lv.clone());
                    self.nen("Đang ghép chữ", move |tt, dung| {
                        let mut clips = std::mem::take(&mut tt.lock().unwrap().clips);
                        let mut n = 0usize;
                        let mut tong_locres = 0usize;
                        if crate::viet_hoa::unreal::nhan_dang(&dir).is_some() {
                            let t2 = tt.clone();
                            let bc = Bao(tt.clone());
                            match lt::ghep_chu_unreal(
                                &dir,
                                &ten,
                                &mut clips,
                                dung,
                                &move |s| t2.lock().unwrap().thong_bao = s.to_string(),
                                &bc,
                            ) {
                                Ok((en_c, _, tong_l)) => {
                                    n = en_c;
                                    tong_locres = tong_l;
                                }
                                Err(e) => {
                                    tt.lock().unwrap().thong_bao =
                                        format!("Không đọc được .locres trong .pak ({e}), thử quét file chữ rời...");
                                }
                            }
                        }
                        if n == 0 {
                            let mut v = ViecFile::moi(&dir, &ten);
                            v.viec.dung = dung.clone();
                            let d2 = dung.clone();
                            if v.kq_quet.is_none() {
                                let t2 = tt.clone();
                                v.quet(&move |s| t2.lock().unwrap().thong_bao = s.to_string(), &move || d2.load(Ordering::Relaxed));
                            }
                            v.doc_chon();
                            let tim = |en: &str| v.viec.tim(en);
                            n = lt::ghep_chu(&mut clips, &v.chu, &tim);
                            let thieu: Vec<String> = clips.iter().filter(|c| c.en.is_some() && c.vi.is_none()).filter_map(|c| c.en.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                            if !thieu.is_empty() {
                                let bc = Bao(tt.clone());
                                let _ = v.viec.chay_offline(thieu, &bc);
                                let tim = |en: &str| v.viec.tim(en);
                                n = lt::ghep_chu(&mut clips, &v.chu, &tim);
                            }
                        }
                        let co = clips.iter().filter(|c| c.vi.is_some()).count();
                        luu(&lv2, &clips);
                        tt.lock().unwrap().clips = clips;
                        if tong_locres > 0 && co == 0 {
                            Ok(format!(
                                "Đã đọc {tong_locres} câu từ .locres trong .pak nhưng chưa khớp tự động được tên file âm thanh nào. Hãy bấm Xuất bảng ghép (CSV), điền cột tieng_viet cho các câu muốn lồng rồi bấm Nạp bảng ghép (CSV)."
                            ))
                        } else {
                            Ok(format!("Ghép được {n} file với câu chữ, {co} file đã có tiếng Việt. Thiếu thì xuất CSV, tự điền cột tieng_viet rồi nạp lại."))
                        }
                    });
                }
                if ui.add_enabled(!ban && so_clip > 0, egui::Button::new("Xuất bảng ghép (CSV)")).clicked() {
                    let ten_csv = format!(
                        "{}_long_tieng.csv",
                        lt::thu_muc_lv(std::path::Path::new(""), &g.ten)
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                    );
                    if let Some(p) = duong_dan::chon_file_luu(
                        "Xuất bảng lồng tiếng (.csv)",
                        &ten_csv,
                        ("CSV", &["csv"]),
                        false,
                        "Xuất file CSV lồng tiếng",
                    ) {
                        let r = lt::xuat_csv(&self.tt.lock().unwrap().clips, &p);
                        self.tt.lock().unwrap().thong_bao = match r {
                            Ok(n) => {
                                duong_dan::mo_explorer(&p);
                                format!("Đã xuất {n} dòng ra {}. Sửa cột nguoi / tieng_anh / tieng_viet rồi bấm Nạp.", p.display())
                            }
                            Err(e) => format!("Lỗi: {e}"),
                        };
                    }
                }
                if ui.add_enabled(!ban && so_clip > 0, egui::Button::new("Nạp bảng ghép (CSV)")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() {
                        let kq = lt::nap_csv(&mut self.tt.lock().unwrap().clips, &p);
                        let mut t = self.tt.lock().unwrap();
                        t.thong_bao = match kq {
                            Ok(n) => {
                                luu(&lv, &t.clips);
                                format!("Đã nạp {n} dòng.")
                            }
                            Err(e) => format!("Lỗi: {e}"),
                        };
                    }
                }
            });
        });

        let so = crate::them_giong::SO_LAN_LUU.load(Ordering::SeqCst);
        if so != self.kho_so {
            self.kho_so = so;
            self.kho = clone_giong::liet_ke();
        }
        if let Some(gm) = self.tt.lock().unwrap().gan_moi.take() {
            self.gan = gm;
        }
        the(ui, "3. GIỌNG TỪNG NGƯỜI", |ui| {
            ui.horizontal_wrapped(|ui| {
                self.them.nut(ui);
                if crate::kieu::nut_tien_do(
                    ui,
                    "long_tieng",
                    "Tự chia giọng theo giới tính & độ tuổi",
                    "Đang chia",
                    crate::kieu::XANH_BIEN,
                    !ban && so_clip > 0 && !self.kho.is_empty(),
                ) {
                    let (dir, lv2) = (g.thu_muc.clone(), lv.clone());
                    self.nen("Đang tự chia giọng", move |tt, dung| {
                        let clips = tt.lock().unwrap().clips.clone();
                        let t2 = tt.clone();
                        let gan = lt::tu_chia_giong(&dir, &lv2, &clips, dung, &move |s| {
                            t2.lock().unwrap().thong_bao = s.to_string();
                        })?;
                        let _ = std::fs::create_dir_all(&lv2);
                        let _ = std::fs::write(
                            lv2.join("gan.json"),
                            serde_json::to_vec(&gan).unwrap_or_default(),
                        );
                        let n = gan.len();
                        tt.lock().unwrap().gan_moi = Some(gan);
                        Ok(format!(
                            "Đã tự chia giọng từ kho cho {n} nhân vật (theo giới tính, độ tuổi & cao độ F0 giọng gốc)."
                        ))
                    });
                }
            });
            let mut dem: HashMap<String, (usize, usize)> = HashMap::new();
            for c in self.tt.lock().unwrap().clips.iter() {
                let e = dem.entry(c.nguoi.clone()).or_default();
                e.0 += 1;
                if c.vi.is_some() {
                    e.1 += 1;
                }
            }
            let mut ds: Vec<(String, usize, usize)> =
                dem.into_iter().map(|(n, (t, v))| (n, t, v)).collect();
            ds.sort_by_key(|(n, t, v)| (std::cmp::Reverse(*v), std::cmp::Reverse(*t), n.clone()));
            let so_co_vi = ds.iter().filter(|(_, _, v)| *v > 0).count();
            ui.horizontal_wrapped(|ui| {
                if !ds.is_empty() {
                    let nhan_mo = if so_co_vi > 0 {
                        format!(
                            "Mở bảng nhân vật cỡ lớn ({so_co_vi} có câu Việt / {} người)...",
                            ds.len()
                        )
                    } else {
                        format!("Mở bảng nhân vật cỡ lớn ({} người)...", ds.len())
                    };
                    if ui
                        .button(RichText::new(nhan_mo).strong())
                        .on_hover_text("Mở cửa sổ lớn riêng để xem, tìm kiếm và gán giọng cho từng nhân vật")
                        .clicked()
                    {
                        self.mo_bang_nguoi = true;
                    }
                }
            });
            if ds.is_empty() {
                ui.label(RichText::new("Chưa có người nói nào — bấm Quét file âm thanh trước.").weak());
            }
            let mut doi = false;
            if !ds.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt("lt_ds_nhanh")
                    .min_scrolled_height(180.0)
                    .max_height(240.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (ng, tong_c, vi_c) in ds.iter().take(80) {
                            ui.horizontal(|ui| {
                                let nhan = if *vi_c > 0 {
                                    format!("{ng} ({vi_c}/{tong_c} câu)")
                                } else {
                                    format!("{ng} ({tong_c} file)")
                                };
                                ui.label(nhan);
                                if let Some(f) = self.gan.get(ng) {
                                    if ui.small_button("▶").on_hover_text("Nghe giọng đang gán").clicked() {
                                        crate::giong_doc::phat_wav(&clone_giong::kho_giong().join(f));
                                    }
                                }
                                let hien = self
                                    .gan
                                    .get(ng)
                                    .map(|s| s.trim_end_matches(".wav").to_string())
                                    .unwrap_or_else(|| "nhái giọng gốc".into());
                                if ui
                                    .button(format!("Gán giọng: {hien}"))
                                    .on_hover_text("Mở bảng chọn giọng cỡ lớn (3 cột)")
                                    .clicked()
                                {
                                    self.kho = clone_giong::liet_ke();
                                    self.nguoi_dang_chon = Some(ng.clone());
                                    self.bang_giong.mo_bang(
                                        format!("Chọn giọng cho {ng}"),
                                        self.gan.get(ng).cloned(),
                                        true,
                                    );
                                }
                            });
                        }
                    });
            }

            if self.mo_bang_nguoi {
                let mut mo = self.mo_bang_nguoi;
                let mut dong = false;
                egui::Window::new(format!("Giọng từng nhân vật – {}", g.ten))
                    .id(egui::Id::new("lt_bang_nhan_vat_lon"))
                    .open(&mut mo)
                    .collapsible(false)
                    .resizable(true)
                    .default_size([960.0, 620.0])
                    .min_width(680.0)
                    .min_height(420.0)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Tìm nhân vật:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.tim_nguoi)
                                    .desired_width(240.0)
                                    .hint_text("gõ tên nhân vật..."),
                            );
                            if !self.tim_nguoi.is_empty() && ui.small_button("✕").clicked() {
                                self.tim_nguoi.clear();
                            }
                            ui.separator();
                            if so_co_vi > 0 {
                                ui.selectable_value(
                                    &mut self.loc_nguoi,
                                    0,
                                    format!("Có câu Việt ({so_co_vi})"),
                                );
                            }
                            ui.selectable_value(
                                &mut self.loc_nguoi,
                                1,
                                format!("Tất cả ({})", ds.len()),
                            );
                            ui.selectable_value(&mut self.loc_nguoi, 2, "Chưa gán giọng");
                        });

                        let tu_khoa = self.tim_nguoi.trim().to_lowercase();
                        let loc: Vec<&(String, usize, usize)> = ds
                            .iter()
                            .filter(|(ng, _, vi_c)| {
                                if !tu_khoa.is_empty() && !ng.to_lowercase().contains(&tu_khoa) {
                                    return false;
                                }
                                match self.loc_nguoi {
                                    0 if so_co_vi > 0 => *vi_c > 0,
                                    2 => !self.gan.contains_key(ng),
                                    _ => true,
                                }
                            })
                            .collect();

                        ui.label(
                            RichText::new(format!(
                                "Hiển thị {}/{} nhân vật — bấm ▶ để nghe giọng đang gán, bấm \"Gán giọng\" để mở bảng chọn 3 cột.",
                                loc.len(),
                                ds.len()
                            ))
                            .small()
                            .weak(),
                        );
                        ui.separator();

                        let chieu_cao = (ui.available_height() - 44.0).max(240.0);
                        egui::ScrollArea::vertical()
                            .id_salt("lt_ds_lon_scroll")
                            .max_height(chieu_cao)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if loc.is_empty() {
                                    ui.label(RichText::new("Không có nhân vật nào phù hợp bộ lọc.").weak());
                                    return;
                                }
                                egui::Grid::new("lt_ds_lon_grid")
                                    .num_columns(3)
                                    .striped(true)
                                    .spacing([12.0, 6.0])
                                    .show(ui, |ui| {
                                        for (ng, tong_c, vi_c) in loc {
                                            let nhan = if *vi_c > 0 {
                                                format!("{ng} ({vi_c}/{tong_c} câu)")
                                            } else {
                                                format!("{ng} ({tong_c} file)")
                                            };
                                            ui.label(nhan);
                                            if let Some(f) = self.gan.get(ng) {
                                                if ui
                                                    .small_button("▶")
                                                    .on_hover_text("Nghe giọng đang gán")
                                                    .clicked()
                                                {
                                                    crate::giong_doc::phat_wav(
                                                        &clone_giong::kho_giong().join(f),
                                                    );
                                                }
                                            } else {
                                                ui.label("");
                                            }
                                            let hien = self
                                                .gan
                                                .get(ng)
                                                .map(|s| s.trim_end_matches(".wav").to_string())
                                                .unwrap_or_else(|| "nhái giọng gốc".into());
                                            if ui
                                                .button(format!("Gán giọng: {hien}"))
                                                .on_hover_text("Mở bảng chọn giọng cỡ lớn (3 cột)")
                                                .clicked()
                                            {
                                                self.kho = clone_giong::liet_ke();
                                                self.nguoi_dang_chon = Some(ng.clone());
                                                self.bang_giong.mo_bang(
                                                    format!("Chọn giọng cho {ng}"),
                                                    self.gan.get(ng).cloned(),
                                                    true,
                                                );
                                            }
                                            ui.end_row();
                                        }
                                    });
                            });

                        ui.separator();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Đóng").clicked() {
                                dong = true;
                            }
                        });
                    });
                self.mo_bang_nguoi = mo && !dong;
            }

            match self.bang_giong.ve(ui.ctx(), &self.kho) {
                crate::chon_giong::KetQuaChon::Chon(f) => {
                    if let Some(ng) = self.nguoi_dang_chon.clone() {
                        self.gan.insert(ng, f);
                        doi = true;
                    }
                }
                crate::chon_giong::KetQuaChon::NhaiGoc => {
                    if let Some(ng) = self.nguoi_dang_chon.clone() {
                        self.gan.remove(&ng);
                        doi = true;
                    }
                }
                crate::chon_giong::KetQuaChon::LamMoiKho => {
                    self.kho = clone_giong::liet_ke();
                }
                crate::chon_giong::KetQuaChon::Khong => {}
            }
            if doi {
                let _ = std::fs::create_dir_all(&lv);
                let _ = std::fs::write(
                    lv.join("gan.json"),
                    serde_json::to_vec(&self.gan).unwrap_or_default(),
                );
            }
            ui.label(RichText::new("Kho giọng: tạo ở mục Clone giọng. Bấm \"Tự chia giọng theo giới tính & độ tuổi\" để tự gán, hoặc bấm \"Gán giọng\" ở từng người để mở bảng chọn 3 cột.").small().weak());
        });

        the(ui, "4. LỒNG TIẾNG VÀ CÀI", |ui| {
            let co_viet = self.tt.lock().unwrap().clips.iter().any(|c| c.vi.is_some());
            let da_lam = lv.join("LongTieng").is_dir();
            let da_cai = lt::da_cai(&lv);
            if let Some(tb) = crate::am_luong::ve(
                ui,
                crate::am_luong::Loai::Game,
                &mut self.am_db,
                0.0,
                std::slice::from_ref(&lv),
            ) {
                self.tt.lock().unwrap().thong_bao = tb;
            }
            let am_db = self.am_db;
            if !co_viet && so_clip > 0 {
                ui.label(
                    RichText::new(format!(
                        "Chưa có câu tiếng Việt nào (0/{so_clip} file) — bấm \"Ghép chữ + dịch câu còn thiếu\" ở mục 2 (hoặc Nạp bảng ghép CSV) trước để mở nút Lồng tiếng."
                    ))
                    .color(Color32::YELLOW),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if crate::kieu::nut_tien_do(ui, "long_tieng", "Lồng tiếng", "Đang lồng", crate::kieu::CAM, !ban && co_viet) {
                    let (dir, lv2, gan) = (g.thu_muc.clone(), lv.clone(), self.gan.clone());
                    let gan: HashMap<String, PathBuf> = gan.into_iter().map(|(k, v)| (k, clone_giong::kho_giong().join(v))).collect();
                    self.nen("Đang lồng tiếng", move |tt, dung| {
                        let _ai = crate::ai_local::KhoaLongTieng::vao()?;
                        let clips = tt.lock().unwrap().clips.clone();
                        let (t1, t2) = (tt.clone(), tt.clone());
                        let kq = lt::long_tieng(
                            &dir,
                            &lv2,
                            &clips,
                            &gan,
                            am_db,
                            dung,
                            &move |s| t1.lock().unwrap().thong_bao = s.to_string(),
                            &move |a, b, s| {
                                let mut t = t2.lock().unwrap();
                                t.tien = if b > 0 { a as f32 / b as f32 } else { 0.0 };
                                t.thong_bao = format!("Lồng tiếng{s} ({a}/{b})");
                            },
                        )?;
                        Ok(match kq {
                            None => "Đã dừng – bấm lại để làm tiếp.".to_string(),
                            Some(k) => format!("Xong {} file của {} người (thiếu giọng mẫu: {}). Bấm Cài vào game.", k.da_lam, k.nguoi, k.thieu_mau.len()),
                        })
                    });
                }
                if crate::kieu::nut_tien_do(ui, "long_tieng", "Cài vào game", "Đang cài", crate::kieu::TIM, !ban && da_lam) {
                    let (dir, lv2) = (g.thu_muc.clone(), lv.clone());
                    self.nen("Đang cài", move |_, _| {
                        let n = lt::cai(&dir, &lv2)?;
                        if lt::la_goi_unreal_pak(&lv2) {
                            Ok(format!(
                                "Đã đóng gói mod {} ({n} file thoại) vào thư mục Paks của game (không sửa file gốc).",
                                lt::TEN_MOD_UNREAL
                            ))
                        } else {
                            Ok(format!(
                                "Đã chép {n} file lồng tiếng vào game (bản gốc ở {}\\sao_luu_goc).",
                                lv2.display()
                            ))
                        }
                    });
                }
                if ui.add_enabled(!ban && da_cai, egui::Button::new("Gỡ – trả lại giọng gốc")).clicked() {
                    let (dir, lv2) = (g.thu_muc.clone(), lv.clone());
                    self.nen("Đang trả lại", move |_, _| {
                        let n = lt::go(&dir, &lv2)?;
                        if lt::la_goi_unreal_pak(&lv2) {
                            Ok(format!("Đã xóa file mod {} – game trở lại giọng gốc.", lt::TEN_MOD_UNREAL))
                        } else {
                            Ok(format!("Đã trả lại {n} file gốc."))
                        }
                    });
                }
                if ui.add_enabled(ban, egui::Button::new("Dừng")).clicked() {
                    self.dung.store(true, Ordering::SeqCst);
                }
            });
            ui.label(RichText::new("Cần app VieNeu (GPU). Tắt game trước khi cài. Chạy lại = làm tiếp phần chưa xong. Nếu dịch còn thiếu, thêm bằng mục Làm tự động hoặc CSV.").small().weak());
        });

        if ban {
            ui.add(
                egui::ProgressBar::new(tien)
                    .show_percentage()
                    .animate(tien == 0.0),
            );
        }
        if !tb.is_empty() {
            ui.label(RichText::new(tb).color(if loi {
                Color32::LIGHT_RED
            } else {
                Color32::YELLOW
            }));
        }
        let _ = dich::claude::co_khoa;
    }
}
