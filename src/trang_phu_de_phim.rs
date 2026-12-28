//! Trang Phụ đề phim: dán link / chọn file phim → AI nghe → dịch → .srt tiếng Việt → mở phim.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use crate::phu_de_phim::{self as pdp, ViecPhim};
use crate::viet_hoa::viec_dich::BaoCao;
use crate::{dich, duong_dan};

#[derive(Default)]
struct Tt {
    dang_ban: bool,
    thong_bao: String,
    loi: bool,
    xong: bool,
    /// tiến độ 0..1
    tien: f32,
    phim: Option<PathBuf>,
    srt: Option<PathBuf>,
    thu_muc: Option<PathBuf>,
    /// phim đã trộn giọng thuyết minh
    phim_tm: Option<PathBuf>,
    /// phim + phụ đề chờ mở bằng trình xem của app (luồng nền đặt, giao diện mở)
    cho_mo: Option<(PathBuf, Option<PathBuf>)>,
}

/// Bắt đầu một việc nền nhưng GIỮ phim / phụ đề / thư mục đã có (để nút Mở phim, Xuất phim vẫn dùng được).
fn bat_viec_giu_phim(t: &mut Tt, tb: &str) {
    let (phim, srt, thu_muc, phim_tm) = (
        t.phim.take(),
        t.srt.take(),
        t.thu_muc.take(),
        t.phim_tm.take(),
    );
    *t = Tt {
        dang_ban: true,
        thong_bao: tb.to_string(),
        phim,
        srt,
        thu_muc,
        phim_tm,
        ..Default::default()
    };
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

/// Một dòng thoại để chia người nói.
struct DongNguoi {
    gio: f64,
    den: f64,
    en: String,
    vi: String,
    /// "" = giọng chung
    nguoi: String,
}

#[derive(Default)]
struct DsNguoi {
    dong: Vec<DongNguoi>,
    bao: String,
    dang: bool,
    /// file phim và thư mục làm việc (để nghe giọng thật)
    phim: Option<std::path::PathBuf>,
    tm: Option<std::path::PathBuf>,
}

fn giong_mac_dinh_cho(nhan: &str, _so_nam: usize, chung: &str) -> String {
    let l = nhan.to_lowercase();
    let so = nhan.chars().find_map(|c| c.to_digit(10)).unwrap_or(1) as usize;
    let g = &crate::thuyet_minh::GIONG;
    if l.starts_with("nam") {
        g[(so.max(1) - 1) % 3].0.to_string()
    } else if l.starts_with("nữ") || l.starts_with("nu") {
        g[3 + (so.max(1) - 1) % 3].0.to_string()
    } else if l.starts_with("trẻ") {
        g[4].0.to_string()
    } else if l.starts_with("kể") {
        g[0].0.to_string()
    } else {
        chung.to_string()
    }
}

fn chon_giong(ui: &mut egui::Ui, id: &str, hien: &mut String, kho: &[String]) {
    let da_train = crate::viet_hoa::train_giong::liet_ke_da_train();
    let ten = if let Some(tid) = hien.strip_prefix("train:") {
        da_train
            .iter()
            .find(|g| g.id == tid)
            .map(|g| format!("{} (đã train)", g.ten))
            .unwrap_or_else(|| format!("{tid} (đã train)"))
    } else if let Some(f) = hien.strip_prefix("kho:") {
        format!("{f} (giọng của bạn)")
    } else {
        hien.clone()
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(ten)
        .width(220.0)
        .show_ui(ui, |ui| {
            for (g, m) in crate::thuyet_minh::GIONG.iter() {
                ui.selectable_value(hien, g.to_string(), format!("{g} ({m})"));
            }
            if !da_train.is_empty() {
                ui.separator();
                ui.label(RichText::new("Giọng đã train (LoRA)").small().weak());
                for g in &da_train {
                    ui.selectable_value(
                        hien,
                        format!("train:{}", g.id),
                        format!("{} (LoRA)", g.ten),
                    );
                }
            }
            if !kho.is_empty() {
                ui.separator();
                for f in kho {
                    ui.selectable_value(hien, format!("kho:{f}"), f);
                }
            }
        });
}

pub struct TrangPhuDePhim {
    studio: crate::video_studio::Studio,
    preview: crate::video_preview::Preview,
    thu_vien: crate::thu_vien_phim::ThuVien,
    /// thuyết minh nhiều giọng: người nói → giọng
    nhieu_giong: bool,
    /// sau khi AI chia, nghe giọng thật (cao độ + mô hình) để sửa nam / nữ cho đúng
    kiem_giong: bool,
    /// cửa sổ chọn người nói từng dòng đang mở
    mo_ds_nguoi: bool,
    nguoi: Vec<String>,
    giong_nguoi: HashMap<String, String>,
    ds: Arc<Mutex<DsNguoi>>,
    nguon: String,
    claude: bool,
    gioi_han: f64,
    tt: Arc<Mutex<Tt>>,
    dung: Arc<AtomicBool>,
    /// thuyết minh
    /// "Thiện Minh" (dựng sẵn) hoặc "kho:<tên file>" (giọng của bạn)
    giong: String,
    kho: Vec<String>,
    kho_so: usize,
    them: crate::them_giong::ThemGiong,
    theo_cam_xuc: bool,
    nhan_nha: bool,
    cuong_do: f64,
    chi_thu: bool,
    /// nhờ AI local rút gọn câu thuyết minh quá dài
    ai_rut_gon: bool,
    /// tách giọng gốc khỏi nhạc nền trước khi trộn
    tach_giong: bool,
    /// dời giọng thuyết minh (giây): âm = sớm hơn
    lech_giong: f64,
    /// dB thêm cho giọng thuyết minh
    am_db: f64,
    /// bảng cách đọc tên riêng (mỗi dòng: Tên => cách viết để đọc)
    ten_doc: String,
    /// vùng chữ Anh dính trong hình để AI xóa
    che: pdp::Che,
    /// bố cục chia khung kéo thả (egui_tiles) cho trang Phụ đề phim
    tree_pdp: Option<egui_tiles::Tree<PhuDePane>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PhuDePane {
    PhuDeNguon,
    XoaChuAnh,
    ThuyetMinh,
}

fn tao_cay_phu_de() -> egui_tiles::Tree<PhuDePane> {
    let mut tiles = egui_tiles::Tiles::default();
    let trai_tren = tiles.insert_pane(PhuDePane::PhuDeNguon);
    let trai_duoi = tiles.insert_pane(PhuDePane::XoaChuAnh);
    let phai = tiles.insert_pane(PhuDePane::ThuyetMinh);

    let mut cot_trai = egui_tiles::Linear::new(
        egui_tiles::LinearDir::Vertical,
        vec![trai_tren, trai_duoi],
    );
    cot_trai.shares.set_share(trai_tren, 0.62);
    cot_trai.shares.set_share(trai_duoi, 0.38);
    let trai = tiles.insert_container(cot_trai);

    let mut goc = egui_tiles::Linear::new(
        egui_tiles::LinearDir::Horizontal,
        vec![trai, phai],
    );
    goc.shares.set_share(trai, 0.50);
    goc.shares.set_share(phai, 0.50);
    let root = tiles.insert_container(goc);

    egui_tiles::Tree::new("phu_de_phim_tiles", root, tiles)
}

impl Default for TrangPhuDePhim {
    fn default() -> Self {
        Self {
            studio: Default::default(),
            preview: Default::default(),
            thu_vien: Default::default(),
            nhieu_giong: false,
            kiem_giong: true,
            mo_ds_nguoi: false,
            nguoi: Vec::new(),
            giong_nguoi: HashMap::new(),
            ds: Arc::new(Mutex::new(DsNguoi::default())),
            nguon: String::new(),
            claude: dich::claude::co_khoa(),
            gioi_han: 1.0,
            tt: Arc::new(Mutex::new(Tt::default())),
            dung: Arc::new(AtomicBool::new(false)),
            giong: "Thiện Minh".into(),
            kho: crate::viet_hoa::clone_giong::liet_ke_chinh(),
            kho_so: 0,
            them: Default::default(),
            theo_cam_xuc: true,
            nhan_nha: true,
            cuong_do: 0.7,
            chi_thu: false,
            ai_rut_gon: false,
            tach_giong: false,
            lech_giong: 0.0,
            am_db: crate::am_luong::doc(crate::am_luong::Loai::Phim),
            ten_doc: crate::thuyet_minh::doc_ten_doc()
                .iter()
                .map(|(a, b)| format!("{a} => {b}"))
                .collect::<Vec<_>>()
                .join("\n"),
            che: pdp::Che::doc(),
            tree_pdp: Some(tao_cay_phu_de()),
        }
    }
}

impl TrangPhuDePhim {
    /// Chép phim thuyết minh sang thư mục người dùng chọn.
    fn xuat_chep(&mut self, nguon: PathBuf, thu_muc: PathBuf) {
        let tt = self.tt.clone();
        tt.lock().unwrap().thong_bao = "Đang chép phim thuyết minh...".into();
        std::thread::spawn(move || {
            let kq = (|| -> anyhow::Result<PathBuf> {
                std::fs::create_dir_all(&thu_muc)?;
                let ten = nguon
                    .file_name()
                    .ok_or_else(|| anyhow::anyhow!("tên file không hợp lệ"))?;
                let mut ra = thu_muc.join(ten);
                let mut n = 2;
                while ra.exists() {
                    let st = nguon.file_stem().unwrap_or_default().to_string_lossy();
                    let ex = nguon.extension().unwrap_or_default().to_string_lossy();
                    ra = thu_muc.join(format!("{st}_{n}.{ex}"));
                    n += 1;
                }
                std::fs::copy(&nguon, &ra)?;
                Ok(ra)
            })();
            let mut t = tt.lock().unwrap();
            match kq {
                Ok(p) => {
                    (t.thong_bao, t.loi) =
                        (format!("Đã xuất phim thuyết minh: {}", p.display()), false)
                }
                Err(e) => (t.thong_bao, t.loi) = (format!("Lỗi: không chép được phim: {e}"), true),
            }
        });
    }

    fn video_hien_tai(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        let t = self.tt.lock().unwrap();
        let source = PathBuf::from(self.nguon.trim().trim_matches('"'));
        let video = t
            .phim
            .clone()
            .or_else(|| source.is_file().then_some(source));
        let srt = t.srt.clone().or_else(|| {
            video
                .as_ref()
                .map(|v| v.with_extension("srt"))
                .filter(|s| s.is_file())
        });
        (video, srt)
    }
    pub fn poll_video(&mut self, ctx: &egui::Context) {
        let cho = self.tt.lock().unwrap().cho_mo.take();
        if let Some((p, s)) = cho {
            self.preview.mo(&p, s.as_deref());
        }
        self.preview.poll_close(ctx);
        if self.preview.dang_mo() {
            if let Some(m) = self.preview.dang_phat() {
                let p = m.phim.clone();
                self.thu_vien.ghi_gan_day(&p);
            }
        }
    }
    /// Trang Trình phát video (thư viện kiểu Media Player).
    pub fn ve_video(&mut self, ui: &mut egui::Ui) {
        self.thu_vien.ve(ui, &mut self.preview);
    }
    /// Thanh phát nhỏ ở đáy app.
    pub fn ve_thanh_mini(&mut self, ui: &mut egui::Ui) {
        self.thu_vien.ve_thanh_mini(ui, &mut self.preview);
    }
    pub fn dang_phat_phim(&self) -> bool {
        self.preview.dang_mo()
    }
    pub fn ve_studio(&mut self, ui: &mut egui::Ui) {
        let (video, sub) = self.video_hien_tai();
        let dang_phat = self
            .preview
            .dang_phat()
            .map(|m| m.phim.clone())
            .zip(self.preview.trang_thai().map(|t| t.pos));
        self.studio.ve(
            ui,
            video.as_deref(),
            sub.as_deref(),
            dang_phat.as_ref().map(|(p, t)| (p.as_path(), *t)),
        );
    }
    pub fn dang_ky_tt(&self) {
        let t = self.tt.clone();
        crate::tien_trinh::dang_ky(
            "phu_de_phim",
            crate::tien_trinh::co_dinh(self.dung.clone()),
            move || {
                let g = t.lock().unwrap();
                crate::tien_trinh::Anh {
                    dang_ban: g.dang_ban,
                    ten: "Phụ đề phim".into(),
                    thong_bao: g.thong_bao.clone(),
                    tien: (g.tien > 0.0).then_some(g.tien),
                    loi: g.loi,
                }
            },
        );
    }

    /// Nạp các dòng thoại của phim (đã tạo phụ đề) để chia người nói.
    fn nap_dong(&self) {
        let nguon = self.nguon.trim().trim_matches('"').to_string();
        let ds = self.ds.clone();
        {
            let mut g = ds.lock().unwrap();
            if g.dang {
                return;
            }
            g.dang = true;
            g.bao = "Đang nạp thoại phim...".into();
        }
        std::thread::spawn(move || {
            let kq = (|| -> anyhow::Result<(Vec<DongNguoi>, Option<std::path::PathBuf>, std::path::PathBuf)> {
                if nguon.is_empty() {
                    anyhow::bail!("dán link phim hoặc chọn file phim trước");
                }
                let v = ViecPhim::moi(&nguon)?;
                if v.dong.is_empty() {
                    anyhow::bail!("chưa có phụ đề – bấm Tạo phụ đề tiếng Việt trước");
                }
                let phim = v.phim.as_ref().map(|p| p.duong_dan.clone());
                let ds_dong = v
                    .dong
                    .iter()
                    .map(|(a, b, c)| DongNguoi {
                        gio: *a,
                        den: *b,
                        en: c.clone(),
                        vi: v.viec.tim(c).unwrap_or_default(),
                        nguoi: String::new(),
                    })
                    .collect();
                Ok((ds_dong, phim, v.thu_muc_phim()))
            })();
            let mut g = ds.lock().unwrap();
            g.dang = false;
            match kq {
                Ok((d, phim, tm)) => {
                    g.bao = format!("Đã nạp {} dòng thoại.", d.len());
                    g.dong = d;
                    g.phim = phim;
                    g.tm = Some(tm);
                }
                Err(e) => g.bao = format!("Lỗi: {e}"),
            }
        });
    }

    /// AI local đoán người nói cho từng dòng (nhường GPU cho VieNeu: AI chạy xong mới thuyết minh).
    fn ai_chia(&self) {
        let ds = self.ds.clone();
        let kiem = self.kiem_giong;
        {
            let mut g = ds.lock().unwrap();
            if g.dang || g.dong.is_empty() {
                return;
            }
            g.dang = true;
            g.bao = "AI đang chia người nói...".into();
        }
        std::thread::spawn(move || {
            let kq = (|| -> anyhow::Result<(usize, String)> {
                crate::ai_local::tu_mo(&|m| ds.lock().unwrap().bao = m.to_string())?;
                let cau: Vec<(String, String)> = ds
                    .lock()
                    .unwrap()
                    .dong
                    .iter()
                    .map(|d| (d.en.clone(), d.vi.clone()))
                    .collect();
                let mut nhan: Vec<String> = Vec::new();
                for (k, lo) in cau.chunks(30).enumerate() {
                    let ngu: Vec<(String, String)> = if k == 0 {
                        vec![]
                    } else {
                        let b = k * 30;
                        (b.saturating_sub(3)..b)
                            .map(|i| (cau[i].1.clone(), nhan[i].clone()))
                            .collect()
                    };
                    let mut da_co: Vec<String> = Vec::new();
                    for n in &nhan {
                        if !da_co.contains(n) {
                            da_co.push(n.clone());
                        }
                    }
                    let r = crate::ai_local::chia_nguoi(lo, &da_co, &ngu)?;
                    nhan.extend(r.into_iter().map(|x| x.trim().to_string()));
                    ds.lock().unwrap().bao =
                        format!("AI đang chia người nói {}/{}", nhan.len(), cau.len());
                }
                let mut them = String::new();
                if kiem {
                    let (phim, tm, doan) = {
                        let g = ds.lock().unwrap();
                        (
                            g.phim.clone(),
                            g.tm.clone(),
                            g.dong.iter().map(|d| (d.gio, d.den)).collect::<Vec<_>>(),
                        )
                    };
                    if let (Some(phim), Some(tm)) = (phim, tm) {
                        let bao = |m: &str| ds.lock().unwrap().bao = m.to_string();
                        match crate::gioi_tinh_giong::kiem_tra(&phim, &tm, &doan, &mut nhan, &bao) {
                            Ok(t) => them = t,
                            Err(e) => {
                                them =
                                    format!("Không nghe được giọng thật ({e}) – giữ nhãn của AI.")
                            }
                        }
                    }
                }
                let mut g = ds.lock().unwrap();
                for (d, n) in g.dong.iter_mut().zip(&nhan) {
                    d.nguoi = n.clone();
                }
                Ok((nhan.len(), them))
            })();
            let mut g = ds.lock().unwrap();
            g.dang = false;
            g.bao = match kq {
                Ok((n, them)) => format!("Xong: đã chia người nói cho {n} dòng. {them}\nXem lại bên dưới, sửa người nói của từng dòng hoặc giọng của từng người nếu chưa ưng."),
                Err(e) => format!("Lỗi: {e}"),
            };
        });
    }

    /// Thuyết minh bằng giọng đã chọn (dùng phụ đề đã tạo; chưa có thì báo tạo phụ đề trước).
    fn thuyet_minh(&mut self) {
        let nguon = self.nguon.trim().trim_matches('"').to_string();
        {
            let mut t = self.tt.lock().unwrap();
            if t.dang_ban {
                return;
            }
            if nguon.is_empty() {
                (t.thong_bao, t.loi) = ("Dán link phim hoặc chọn file phim trước.".into(), true);
                return;
            }
            bat_viec_giu_phim(&mut t, "Đang chuẩn bị thuyết minh...");
        }
        let tuy = crate::thuyet_minh::Tuy {
            giong: self.giong.trim_start_matches("kho:").to_string(),
            theo_cam_xuc: self.theo_cam_xuc,
            nhan_nha: self.nhan_nha,
            cuong_do: self.cuong_do,
            thu_dau: self.chi_thu.then_some(10),
            tu_kho: self.giong.strip_prefix("kho:").map(String::from),
            nguoi: if self.nhieu_giong {
                self.ds
                    .lock()
                    .unwrap()
                    .dong
                    .iter()
                    .map(|d| d.nguoi.clone())
                    .collect()
            } else {
                Vec::new()
            },
            giong_nguoi: if self.nhieu_giong {
                self.giong_nguoi.clone()
            } else {
                HashMap::new()
            },
            lech: self.lech_giong,
            tach_giong: self.tach_giong,
            tang_db: self.am_db,
        };
        let ai_rut_gon = self.ai_rut_gon;
        let (tt, dung) = (self.tt.clone(), self.dung.clone());
        dung.store(false, Ordering::SeqCst);
        std::thread::spawn(move || {
            let _thuc = duong_dan::GiuMayThuc::moi();
            let (a, b) = (tt.clone(), tt.clone());
            let kq = (|| -> anyhow::Result<Option<crate::thuyet_minh::KetQua>> {
                let v = ViecPhim::moi(&nguon)?;
                let phim = v
                    .phim
                    .as_ref()
                    .ok_or_else(|| {
                        anyhow::anyhow!("chưa có phim – bấm Tạo phụ đề tiếng Việt trước")
                    })?
                    .duong_dan
                    .clone();
                if v.dong.is_empty() {
                    anyhow::bail!("chưa có phụ đề – bấm Tạo phụ đề tiếng Việt trước");
                }
                tt.lock().unwrap().phim = Some(phim.clone());
                let mut dong: Vec<(f64, f64, String)> = v
                    .dong
                    .iter()
                    .map(|(x, y, c)| (*x, *y, v.viec.tim(c).unwrap_or_default()))
                    .collect();
                if ai_rut_gon {
                    // câu đọc không kịp (13 chữ/giây) → AI local rút gọn; xong thì nhường GPU cho VieNeu
                    let dai: Vec<usize> = (0..dong.len())
                        .filter(|&i| {
                            let khung = dong
                                .get(i + 1)
                                .map(|n| n.0 - dong[i].0 - 0.05)
                                .unwrap_or(8.0)
                                .clamp(0.6, 12.0);
                            dong[i].2.chars().count() as f64 > khung * 13.0
                        })
                        .collect();
                    if !dai.is_empty() && crate::ai_local::san_sang() {
                        let mut xong = 0usize;
                        for lo in dai.chunks(8) {
                            if dung.load(Ordering::SeqCst) {
                                break;
                            }
                            let cau: Vec<(String, f64)> = lo
                                .iter()
                                .map(|&i| {
                                    (
                                        dong[i].2.clone(),
                                        dong.get(i + 1)
                                            .map(|n| n.0 - dong[i].0 - 0.05)
                                            .unwrap_or(8.0)
                                            .clamp(0.6, 12.0),
                                    )
                                })
                                .collect();
                            if let Ok(moi) = crate::ai_local::rut_gon(&cau) {
                                for (&i, m) in lo.iter().zip(moi) {
                                    if !m.trim().is_empty()
                                        && m.chars().count() < dong[i].2.chars().count()
                                    {
                                        dong[i].2 = m.trim().to_string();
                                    }
                                }
                            }
                            xong += lo.len();
                            tt.lock().unwrap().thong_bao =
                                format!("AI local đang rút gọn câu quá dài {xong}/{}", dai.len());
                        }
                    }
                }
                let mut tuy = tuy;
                if tuy.nguoi.len() != dong.len() {
                    tuy.nguoi.clear();
                }
                let _gpu = crate::ai_local::KhoaLongTieng::vao()?;
                crate::thuyet_minh::thuyet_minh(
                    &phim,
                    &dong,
                    &v.thu_muc_phim(),
                    &tuy,
                    &dung,
                    &move |s| a.lock().unwrap().thong_bao = s.to_string(),
                    &move |x, y| {
                        b.lock().unwrap().tien = if y > 0 { x as f32 / y as f32 } else { 0.0 }
                    },
                )
            })();
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            match kq {
                Ok(Some(k)) => {
                    t.xong = true;
                    t.thong_bao = format!(
                        "Xong ✓ Đã thuyết minh {}/{} dòng{}{}. Phim: {}\nBáo cáo từng dòng (đọc lúc nào, dòng nào bị bỏ qua / cắt): {}",
                        k.so_dong,
                        k.tong_dong,
                        if k.bo_qua > 0 { format!(" • bỏ qua {} dòng chưa có bản dịch", k.bo_qua) } else { String::new() },
                        if k.so_cat > 0 { format!(" • {} dòng bị cắt cuối câu vì đọc quá dài", k.so_cat) } else { String::new() },
                        k.phim_moi.display(),
                        k.bao_cao.display()
                    );
                    if !k.ghi_chu.is_empty() {
                        t.thong_bao = format!("{}\n{}", t.thong_bao, k.ghi_chu);
                    }
                    // chép phụ đề Việt cùng tên phim thuyết minh để VLC / trình phát khác tự hiện
                    if let Some(s) = t.srt.clone() {
                        let _ = std::fs::copy(&s, k.phim_moi.with_extension("srt"));
                    }
                    t.phim_tm = Some(k.phim_moi);
                }
                Ok(None) => (t.thong_bao, t.loi) = ("Đã dừng – bấm lại để làm tiếp.".into(), true),
                Err(e) => (t.thong_bao, t.loi) = (format!("Không làm được: {e}"), true),
            }
            duong_dan::nhat_ky(&format!("Thuyết minh phim: {}", t.thong_bao));
        });
    }

    fn ai_sua(&mut self) {
        let nguon = self.nguon.trim().trim_matches('"').to_string();
        {
            let mut t = self.tt.lock().unwrap();
            if t.dang_ban {
                return;
            }
            if nguon.is_empty() {
                (t.thong_bao, t.loi) = (
                    "Dán link phim hoặc chọn file phim trước (phim đã tạo phụ đề).".into(),
                    true,
                );
                return;
            }
            bat_viec_giu_phim(&mut t, "AI local đang soát phụ đề...");
        }
        let (tt, dung) = (self.tt.clone(), self.dung.clone());
        dung.store(false, Ordering::SeqCst);
        std::thread::spawn(move || {
            let kq = (|| -> anyhow::Result<(usize, std::path::PathBuf)> {
                let mut v = ViecPhim::moi(&nguon)?;
                if v.dong.is_empty() {
                    anyhow::bail!("chưa có phụ đề – bấm Tạo phụ đề tiếng Việt trước");
                }
                v.viec.dung = dung.clone();
                v.ai_sua_phu_de(&Bao(tt.clone()))
            })();
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            match kq {
                Ok((n, srt)) => {
                    t.xong = true;
                    t.thong_bao = format!("AI đã sửa {n} câu phụ đề. File: {}", srt.display());
                    t.srt = Some(srt);
                }
                Err(e) => (t.thong_bao, t.loi) = (format!("Không làm được: {e}"), true),
            }
        });
    }

    fn can_khop_srt(&mut self, video: std::path::PathBuf, srt_vao: std::path::PathBuf) {
        {
            let mut t = self.tt.lock().unwrap();
            if t.dang_ban {
                return;
            }
            bat_viec_giu_phim(&mut t, "Đang căn khớp thời gian phụ đề (ffsubsync)...");
        }
        let tt = self.tt.clone();
        std::thread::spawn(move || {
            let ten = srt_vao
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let srt_ra = srt_vao.with_file_name(format!("{ten}_sync.srt"));
            let kq = crate::phu_de_phim::can_khop_ffsubsync(&video, &srt_vao, &srt_ra, &|s| {
                if let Ok(mut t) = tt.lock() {
                    t.thong_bao = s.to_string();
                }
            });
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            match kq {
                Ok(ra) => {
                    t.xong = true;
                    t.thong_bao = format!("Đã căn khớp phụ đề (ffsubsync): {}", ra.display());
                    t.srt = Some(ra);
                }
                Err(e) => (t.thong_bao, t.loi) = (format!("Căn khớp thất bại: {e}"), true),
            }
        });
    }

    fn bat_dau(&mut self) {
        let nguon = self.nguon.trim().trim_matches('"').to_string();
        {
            let mut t = self.tt.lock().unwrap();
            if t.dang_ban {
                return;
            }
            if nguon.is_empty() {
                (t.thong_bao, t.loi) = ("Dán link phim hoặc chọn file phim trước.".into(), true);
                return;
            }
            if !pdp::la_link(&nguon) && !std::path::Path::new(&nguon).is_file() {
                (t.thong_bao, t.loi) = ("Không thấy file phim này.".into(), true);
                return;
            }
            *t = Tt {
                dang_ban: true,
                thong_bao: "Đang bắt đầu...".into(),
                ..Default::default()
            };
        }
        let (tt, dung, claude, gioi_han) = (
            self.tt.clone(),
            self.dung.clone(),
            self.claude,
            self.gioi_han,
        );
        dung.store(false, Ordering::SeqCst);
        std::thread::spawn(move || {
            let _thuc = duong_dan::GiuMayThuc::moi();
            let kq = chay(&nguon, claude, gioi_han, &tt, &dung);
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            match kq {
                Ok(()) => t.xong = true,
                Err(e) => (t.thong_bao, t.loi) = (format!("Không làm được: {e}"), true),
            }
            duong_dan::nhat_ky(&format!("Phụ đề phim: {}", t.thong_bao));
        });
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        use crate::kieu as k;
        let (ban, tb, loi, xong, tien, phim, srt, thu_muc, phim_tm) = {
            let t = self.tt.lock().unwrap();
            (
                t.dang_ban,
                t.thong_bao.clone(),
                t.loi,
                t.xong,
                t.tien,
                t.phim.clone(),
                t.srt.clone(),
                t.thu_muc.clone(),
                t.phim_tm.clone(),
            )
        };
        let (phim, srt) = if phim.is_none() || srt.is_none() {
            let (v, s) = self.video_hien_tai();
            (phim.or(v), srt.or(s))
        } else {
            (phim, srt)
        };
        if ban {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }

        let mut reset_layout = false;
        ui.horizontal(|ui| {
            ui.label(k::dam("Phụ đề & Thuyết minh phim").size(18.0).color(k::CHU));
            ui.label(
                RichText::new("• Kéo tab để chia khung hoặc gộp tab")
                    .size(12.0)
                    .color(k::CHU_MO),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if k::pill_phu(ui, "↺ Đặt lại bố cục", true).clicked() {
                    reset_layout = true;
                }
            });
        });
        ui.add_space(6.0);

        let mut tree = if reset_layout {
            tao_cay_phu_de()
        } else {
            self.tree_pdp.take().unwrap_or_else(tao_cay_phu_de)
        };

        // Nếu menu bên trái yêu cầu mở mục "THUYẾT MINH", kích hoạt tab Thuyết minh nếu đang bị gộp.
        let id_cuon = egui::Id::new("cuon_den");
        let cuon: Option<String> = ui.ctx().data(|d| d.get_temp(id_cuon));
        if let Some(t) = cuon {
            if t.to_lowercase().starts_with("thuyết minh") {
                tree.make_active(|_, tile| {
                    matches!(tile, egui_tiles::Tile::Pane(PhuDePane::ThuyetMinh))
                });
                ui.ctx().data_mut(|d| d.remove::<String>(id_cuon));
            }
        }

        let snap = PhuDeSnap {
            ban,
            tb,
            loi,
            xong,
            tien,
            phim,
            srt,
            thu_muc,
            phim_tm,
        };
        let mut behavior = PhuDeBehavior {
            trang: self,
            snap: &snap,
        };
        tree.ui(&mut behavior, ui);
        self.tree_pdp = Some(tree);
    }

    fn ve_pane_phu_de(&mut self, ui: &mut egui::Ui, s: &PhuDeSnap) {
        use crate::kieu as k;
        let ban = s.ban;
        ui.label(
            RichText::new(
                "Dán link phim (YouTube & đa số trang video) hoặc chọn file trên máy → AI nghe & dịch tạo .srt tiếng Việt. Không hỗ trợ Netflix / Disney+ (DRM).",
            )
            .size(12.5)
            .color(k::CHU_MO),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let rong = (ui.available_width() - 140.0).clamp(160.0, 520.0);
            ui.add_enabled(
                !ban,
                egui::TextEdit::singleline(&mut self.nguon)
                    .desired_width(rong)
                    .hint_text("link phim hoặc đường dẫn file..."),
            );
            if k::pill_phu(ui, "Chọn file phim", !ban).clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter(
                        "Phim",
                        &[
                            "mp4", "mkv", "avi", "mov", "webm", "m4v", "ts", "flv", "wmv", "mp3",
                            "m4a", "wav", "m2ts",
                        ],
                    )
                    .pick_file()
                {
                    self.nguon = p.to_string_lossy().into_owned();
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Máy dịch:").size(13.0).color(k::CHU_PHU));
            ui.selectable_value(&mut self.claude, true, "Claude (hay, vài nghìn đồng/phim)");
            ui.selectable_value(&mut self.claude, false, "Offline (miễn phí)");
            if self.claude {
                ui.label(RichText::new("Giới hạn:").size(13.0).color(k::CHU_PHU));
                for g in [1.0, 2.0, 5.0] {
                    ui.selectable_value(&mut self.gioi_han, g, format!("{g:.0} USD"));
                }
            }
        });
        if self.claude && !dich::claude::co_khoa() {
            ui.label(
                RichText::new("Chưa có mã Claude – lưu mã trong Cài đặt, hoặc chọn Offline.")
                    .size(12.5)
                    .color(k::VANG),
            );
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if k::nut_tien_do(
                ui,
                "phu_de_phim",
                "Tạo phụ đề tiếng Việt",
                "Đang tạo",
                k::VANG,
                !ban,
            ) {
                self.bat_dau();
            }
            if ban && k::pill_nguy_hiem(ui, "Dừng", true).clicked() {
                self.dung.store(true, Ordering::SeqCst);
            }
            if k::pill_phu(ui, "AI local sửa phụ đề", !ban).clicked() {
                self.ai_sua();
            }
            if k::pill_phu(ui, "Mở phim", s.phim.is_some()).clicked() {
                if let Some(p) = &s.phim {
                    self.preview.mo(p, s.srt.as_deref());
                }
            }
            let (xuat_ban, _) = self.studio.trang_thai();
            if k::pill_phu(
                ui,
                "Xuất phim ra thư mục…",
                s.phim.is_some() && s.srt.is_some() && !xuat_ban,
            )
            .on_hover_text("Ghép phụ đề tiếng Việt vào hình và lưu phim mới ở thư mục bạn chọn")
            .clicked()
            {
                if let (Some(v), Some(srt)) = (&s.phim, &s.srt) {
                    if let Some(d) = duong_dan::chon_thu_muc_xuat(
                        "Chọn thư mục để xuất phim (nên chọn ổ D: / E:)",
                        None,
                        false,
                        "Xuất phim ghép phụ đề",
                    ) {
                        self.studio.xuat_nhanh(v, srt, d);
                    }
                }
            }
            if k::pill_phu(ui, "Mở thư mục", s.phim.is_some() || s.thu_muc.is_some()).clicked() {
                if let Some(p) = s.phim.as_ref().or(s.thu_muc.as_ref()) {
                    duong_dan::mo_explorer(p);
                }
            }
        });
        let (xuat_ban, xuat_tb) = self.studio.trang_thai();
        if xuat_ban {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
            ui.add_space(4.0);
            if k::pill_nguy_hiem(ui, "Hủy xuất phim", true).clicked() {
                self.studio.huy();
            }
        }
        if !xuat_tb.is_empty() {
            ui.add_space(4.0);
            ui.label(if xuat_tb.starts_with("Lỗi") {
                RichText::new(&xuat_tb).size(12.5).color(k::LOI_CHU)
            } else {
                RichText::new(&xuat_tb).size(12.5).color(k::CHU_PHU)
            });
        }
        if ban {
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new(s.tien)
                    .show_percentage()
                    .animate(s.tien == 0.0),
            );
        }
        if !s.tb.is_empty() {
            ui.add_space(6.0);
            let m = if s.loi {
                k::LOI_CHU
            } else if s.xong {
                k::OK
            } else {
                k::VANG
            };
            ui.label(RichText::new(&s.tb).size(12.5).color(m));
        }
    }

    fn ve_pane_thuyet_minh(&mut self, ui: &mut egui::Ui, s: &PhuDeSnap) {
        use crate::kieu as k;
        let ban = s.ban;
        ui.label(
            RichText::new(
                "Dùng phụ đề tiếng Việt đã tạo: đọc từng dòng đúng thời điểm, hạ tiếng gốc khi thuyết minh nói, xuất phim mới.",
            )
            .size(12.5)
            .color(k::CHU_MO),
        );
        ui.add_space(6.0);
        ui.add_enabled_ui(!ban, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Giọng:").size(13.0).color(k::CHU_PHU));
                let da_train = crate::viet_hoa::train_giong::liet_ke_da_train();
                let hien = if let Some(tid) = self.giong.strip_prefix("train:") {
                    da_train
                        .iter()
                        .find(|g| g.id == tid)
                        .map(|g| format!("{} (giọng đã train)", g.ten))
                        .unwrap_or_else(|| format!("{tid} (giọng đã train)"))
                } else if let Some(f) = self.giong.strip_prefix("kho:") {
                    format!("{f} (giọng của bạn)")
                } else {
                    crate::thuyet_minh::GIONG
                        .iter()
                        .find(|g| g.0 == self.giong)
                        .map(|g| format!("{} ({})", g.0, g.1))
                        .unwrap_or_else(|| self.giong.clone())
                };
                egui::ComboBox::from_id_salt("tm_giong")
                    .selected_text(hien)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for (g, m) in crate::thuyet_minh::GIONG.iter() {
                            ui.selectable_value(
                                &mut self.giong,
                                g.to_string(),
                                format!("{g} ({m})"),
                            );
                        }
                        if !da_train.is_empty() {
                            ui.separator();
                            ui.label(RichText::new("Giọng đã train (LoRA)").small().weak());
                            for g in &da_train {
                                ui.selectable_value(
                                    &mut self.giong,
                                    format!("train:{}", g.id),
                                    format!("{} (LoRA)", g.ten),
                                );
                            }
                        }
                        if !self.kho.is_empty() {
                            ui.separator();
                            ui.label(RichText::new("Giọng của bạn (kho giọng)").small().weak());
                            for f in self.kho.clone() {
                                ui.selectable_value(&mut self.giong, format!("kho:{f}"), &f);
                            }
                        }
                    });
                let so = crate::them_giong::SO_LAN_LUU.load(Ordering::SeqCst);
                if so != self.kho_so {
                    self.kho_so = so;
                    self.kho = crate::viet_hoa::clone_giong::liet_ke_chinh();
                }
                self.them.nut(ui);
            });
            ui.add_space(4.0);
            k::cong_tac(
                ui,
                &mut self.nhieu_giong,
                "Nhiều giọng: mỗi nhân vật một giọng (AI chia người nói, hoặc tự chọn từng dòng)",
            );
            if self.nhieu_giong {
                self.ve_nhieu_giong(ui);
            }
            k::cong_tac(
                ui,
                &mut self.theo_cam_xuc,
                "Giọng theo cảm xúc (bình thường / gấp rút / buồn theo từng câu)",
            );
            k::cong_tac(
                ui,
                &mut self.nhan_nha,
                "Nhấn nhá theo câu (to nhỏ, nhanh chậm, cao thấp theo dấu câu)",
            );
            if self.nhan_nha {
                ui.horizontal(|ui| {
                    k::thanh_truot(ui, &mut self.cuong_do, 0.3..=1.0, "Độ mạnh nhấn nhá", 1);
                });
            }
            k::cong_tac(
                ui,
                &mut self.ai_rut_gon,
                "AI local rút gọn câu quá dài để đọc kịp (cần mở Ollama)",
            );
            k::cong_tac(
                ui,
                &mut self.tach_giong,
                "Tách giọng gốc khỏi nhạc nền (AI): giữ nhạc & tiếng động, chỉ hạ giọng gốc",
            );
            let noi_mau: Vec<PathBuf> = self
                .ds
                .lock()
                .unwrap()
                .tm
                .iter()
                .map(|t| t.join("thuyet_minh"))
                .collect();
            if let Some(tb) =
                crate::am_luong::ve(ui, crate::am_luong::Loai::Phim, &mut self.am_db, 0.0, &noi_mau)
            {
                self.tt.lock().unwrap().thong_bao = tb;
            }
            k::cong_tac(
                ui,
                &mut self.chi_thu,
                "Chỉ làm thử 10 dòng đầu (bỏ chọn để làm cả phim)",
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Giọng đọc sớm / muộn:").size(13.0).color(k::CHU_PHU));
                ui.add(
                    egui::DragValue::new(&mut self.lech_giong)
                        .speed(0.05)
                        .range(-3.0..=3.0)
                        .suffix(" giây")
                        .fixed_decimals(2),
                )
                .on_hover_text(
                    "Nếu giọng vẫn đọc chậm hơn miệng nhân vật: đặt số âm (vd -0,5) rồi bấm Tạo thuyết minh lại. Số dương = đọc muộn hơn.",
                );
            });
            ui.label(
                RichText::new("Cách đọc tên riêng (mỗi dòng `Tên => cách viết`, vd `Jess => Giét`):")
                    .size(12.0)
                    .color(k::CHU_MO),
            );
            if ui
                .add(
                    egui::TextEdit::multiline(&mut self.ten_doc)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("Jess => Giét"),
                )
                .changed()
            {
                let _ = std::fs::write(crate::thuyet_minh::tep_ten_doc(), &self.ten_doc);
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if k::nut_tien_do(
                ui,
                "phu_de_phim",
                "Tạo thuyết minh",
                "Đang tạo",
                k::VANG,
                !ban,
            ) {
                self.thuyet_minh();
            }
            if k::pill_phu(ui, "Mở phim thuyết minh", s.phim_tm.is_some()).clicked() {
                if let Some(p) = &s.phim_tm {
                    self.preview.mo(p, s.srt.as_deref());
                }
            }
            if k::pill_phu(ui, "Xuất phim thuyết minh…", s.phim_tm.is_some())
                .on_hover_text("Phim hoàn chỉnh: giọng thuyết minh + phụ đề Việt in vào hình")
                .clicked()
            {
                if let Some(p) = &s.phim_tm {
                    if let Some(d) = duong_dan::chon_thu_muc_xuat(
                        "Chọn thư mục để xuất phim thuyết minh (nên chọn ổ D: / E:)",
                        None,
                        false,
                        "Xuất phim thuyết minh",
                    ) {
                        match s.srt.as_ref().filter(|x| x.is_file()) {
                            Some(srt) => {
                                self.studio.xuat_nhanh(p, srt, d);
                            }
                            None => self.xuat_chep(p.clone(), d),
                        }
                    }
                }
            }
            if k::pill_phu(ui, "Căn khớp .srt (ffsubsync)…", !ban)
                .on_hover_text("Tự chỉnh lệch thời gian file phụ đề .srt theo âm thanh của phim")
                .clicked()
            {
                let video_opt = s.phim_tm.clone().or_else(|| {
                    let p = std::path::PathBuf::from(self.nguon.trim().trim_matches('"'));
                    p.is_file().then_some(p)
                });
                if let Some(vid) = video_opt {
                    let srt_opt = s.srt.clone().or_else(|| {
                        rfd::FileDialog::new()
                            .add_filter("Phụ đề SRT", &["srt"])
                            .pick_file()
                    });
                    if let Some(srt) = srt_opt {
                        self.can_khop_srt(vid, srt);
                    }
                } else if let Some(vid) = rfd::FileDialog::new()
                    .set_title("Chọn file phim gốc để căn khớp")
                    .pick_file()
                {
                    if let Some(srt) = rfd::FileDialog::new()
                        .set_title("Chọn file phụ đề .srt cần căn khớp")
                        .add_filter("Phụ đề SRT", &["srt"])
                        .pick_file()
                    {
                        self.can_khop_srt(vid, srt);
                    }
                }
            }
        });
    }
}

struct PhuDeSnap {
    ban: bool,
    tb: String,
    loi: bool,
    xong: bool,
    tien: f32,
    phim: Option<PathBuf>,
    srt: Option<PathBuf>,
    thu_muc: Option<PathBuf>,
    phim_tm: Option<PathBuf>,
}

struct PhuDeBehavior<'a> {
    trang: &'a mut TrangPhuDePhim,
    snap: &'a PhuDeSnap,
}

impl egui_tiles::Behavior<PhuDePane> for PhuDeBehavior<'_> {
    fn tab_title_for_pane(&mut self, pane: &PhuDePane) -> egui::WidgetText {
        let s = match pane {
            PhuDePane::PhuDeNguon => "💬  Phụ đề & Nguồn phim",
            PhuDePane::XoaChuAnh => "✨  Xóa phụ đề in sẵn (AI)",
            PhuDePane::ThuyetMinh => "🎙  Thuyết minh tiếng Việt",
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

    fn tab_bar_color(&self, _visuals: &egui::Visuals) -> Color32 {
        crate::kieu::NEN
    }

    fn tab_bg_color(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<PhuDePane>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> Color32 {
        if state.active {
            crate::kieu::NEN_THE
        } else {
            Color32::TRANSPARENT
        }
    }

    fn tab_outline_stroke(
        &self,
        _visuals: &egui::Visuals,
        _tiles: &egui_tiles::Tiles<PhuDePane>,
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
        _tiles: &egui_tiles::Tiles<PhuDePane>,
        _tile_id: egui_tiles::TileId,
        state: &egui_tiles::TabState,
    ) -> Color32 {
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
                egui::Stroke::new(2.0_f32, crate::kieu::a(crate::kieu::VANG, 180))
            }
            egui_tiles::ResizeState::Dragging => egui::Stroke::new(2.0_f32, crate::kieu::VANG),
        }
    }

    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile_id: egui_tiles::TileId,
        pane: &mut PhuDePane,
    ) -> egui_tiles::UiResponse {
        egui::Frame::NONE
            .fill(crate::kieu::NEN_THE)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("pdp_pane_scroll", *pane as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match pane {
                        PhuDePane::PhuDeNguon => self.trang.ve_pane_phu_de(ui, self.snap),
                        PhuDePane::XoaChuAnh => self.trang.ve_xoa_chu_anh_noi_dung(ui, self.snap.ban),
                        PhuDePane::ThuyetMinh => self.trang.ve_pane_thuyet_minh(ui, self.snap),
                    });
            });
        egui_tiles::UiResponse::None
    }
}

impl TrangPhuDePhim {
    fn ve_nhieu_giong(&mut self, ui: &mut egui::Ui) {
        let (bao, dang, so) = {
            let g = self.ds.lock().unwrap();
            (g.bao.clone(), g.dang, g.dong.len())
        };
        if dang {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(400));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!dang, egui::Button::new("1. Nạp thoại phim"))
                .clicked()
            {
                self.nap_dong();
            }
            if ui
                .add_enabled(!dang && so > 0, egui::Button::new("2. AI chia người nói"))
                .clicked()
            {
                self.ai_chia();
            }
            crate::kieu::cong_tac(
                ui,
                &mut self.kiem_giong,
                "Nghe giọng thật để sửa nam / nữ (chậm hơn, lần đầu tải mô hình ~100 MB)",
            );
            if ui.button("+ Thêm người nói").clicked() {
                let ten = format!("Người {}", self.nguoi.len() + 1);
                self.giong_nguoi.insert(ten.clone(), self.giong.clone());
                self.nguoi.push(ten);
            }
        });
        if !bao.is_empty() {
            ui.label(RichText::new(&bao).small());
        }
        // đồng bộ danh sách người nói với nhãn trong các dòng (AI vừa tạo nhãn mới → gán giọng mặc định theo nam / nữ)
        {
            let g = self.ds.lock().unwrap();
            for d in &g.dong {
                if !d.nguoi.is_empty() && !self.nguoi.contains(&d.nguoi) {
                    self.nguoi.push(d.nguoi.clone());
                    let so_nam = self.nguoi.len();
                    self.giong_nguoi.insert(
                        d.nguoi.clone(),
                        giong_mac_dinh_cho(&d.nguoi, so_nam, &self.giong),
                    );
                }
            }
        }
        if self.nguoi.is_empty() {
            ui.label(RichText::new("Chưa có người nói nào. Bấm \"AI chia người nói\" hoặc \"+ Thêm người nói\". Dòng chưa gán người nói dùng giọng chọn ở trên.").small().weak());
            return;
        }
        ui.label(RichText::new("Giọng của từng người nói:").strong());
        let nguoi = self.nguoi.clone();
        for (i, n) in nguoi.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{n}:"));
                let g = self
                    .giong_nguoi
                    .entry(n.clone())
                    .or_insert_with(|| self.giong.clone());
                chon_giong(ui, &format!("gn{i}"), g, &self.kho);
            });
        }
        if so > 0 {
            ui.add_space(4.0);
            if ui
                .button(format!("Chọn người nói từng dòng ({so} dòng)..."))
                .on_hover_text("Mở cửa sổ liệt kê tất cả các dòng để chọn người nói cho dễ")
                .clicked()
            {
                self.mo_ds_nguoi = true;
            }
            self.cua_so_nguoi_tung_dong(ui.ctx(), &nguoi, so);
        }
    }

    /// Cửa sổ riêng liệt kê mọi dòng thoại: bấm giây để tua phim, chọn người nói cho từng dòng.
    fn cua_so_nguoi_tung_dong(&mut self, ctx: &egui::Context, nguoi: &[String], so: usize) {
        if !self.mo_ds_nguoi {
            return;
        }
        let mut mo = true;
        egui::Window::new(format!("Người nói từng dòng ({so} dòng)"))
            .open(&mut mo)
            .default_size([860.0, 600.0])
            .min_size([520.0, 300.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Bấm số giây để tua phim tới dòng đó; chọn người nói ở ô giữa.")
                        .small()
                        .weak(),
                );
                ui.add_space(4.0);
                let h = ui.text_style_height(&egui::TextStyle::Body) + 10.0;
                let mut g = self.ds.lock().unwrap();
                egui::ScrollArea::vertical()
                    .id_salt("ds_nguoi_cua_so")
                    .auto_shrink([false, false])
                    .show_rows(ui, h, so.min(g.dong.len()), |ui, r| {
                        for i in r {
                            let d = &mut g.dong[i];
                            ui.horizontal(|ui| {
                                if ui.small_button(format!("{:>5.0}s", d.gio)).clicked() {
                                    self.preview.seek((d.gio.max(0.0) * 1000.0) as u64);
                                }
                                egui::ComboBox::from_id_salt(("dn", i))
                                    .selected_text(if d.nguoi.is_empty() {
                                        "(giọng chung)".to_string()
                                    } else {
                                        d.nguoi.clone()
                                    })
                                    .width(140.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut d.nguoi,
                                            String::new(),
                                            "(giọng chung)",
                                        );
                                        for n in nguoi {
                                            ui.selectable_value(&mut d.nguoi, n.clone(), n);
                                        }
                                    });
                                let t: String = d.vi.chars().take(120).collect();
                                ui.label(t);
                            });
                        }
                    });
            });
        self.mo_ds_nguoi = mo;
    }
}

fn chay(
    nguon: &str,
    claude: bool,
    gioi_han: f64,
    tt: &Arc<Mutex<Tt>>,
    dung: &Arc<AtomicBool>,
) -> anyhow::Result<()> {
    let mut v = ViecPhim::moi(nguon)?;
    v.viec.dung = dung.clone();
    tt.lock().unwrap().thu_muc = Some(v.thu_muc_phim());
    let bat_dau = std::time::Instant::now();
    let dat = |s: String| tt.lock().unwrap().thong_bao = s;
    let tien_do = |buoc: &str, a: f64, b: f64| {
        let mut t = tt.lock().unwrap();
        t.tien = if b > 0.0 { (a / b) as f32 } else { 0.0 };
        match buoc {
            "tai" => t.thong_bao = format!("Đang tải phim: {a:.0}%"),
            _ => {
                let con = if a > 30.0 {
                    bat_dau.elapsed().as_secs_f64() / a * (b - a)
                } else {
                    0.0
                };
                t.thong_bao = format!(
                    "AI đang nghe lời thoại: {:.0}/{:.0} phút phim{}",
                    a / 60.0,
                    b / 60.0,
                    if con > 0.0 {
                        format!(" • còn khoảng {:.0} phút", con / 60.0)
                    } else {
                        String::new()
                    }
                );
            }
        }
    };
    {
        // Whisper dùng GPU: nhường chỗ, tắt AI local trong lúc nghe
        let _gpu = crate::ai_local::KhoaLongTieng::vao()?;
        v.tai_va_nghe(None, dung, &|s| dat(s.to_string()), &tien_do)?;
    }
    tt.lock().unwrap().phim = v.phim.as_ref().map(|p| p.duong_dan.clone());
    dat(format!("Đã nghe xong {} dòng – đang dịch...", v.dong.len()));
    let ds = v.cau_can_dich();
    let bc = Bao(tt.clone());
    if claude && dich::claude::co_khoa() {
        v.viec.chay_claude(ds, gioi_han, &bc)?;
    } else {
        v.viec.chay_offline(ds, &bc)?;
    }
    let _ = v.viec.luu();
    if dung.load(Ordering::Relaxed) {
        anyhow::bail!("đã dừng – bấm lại để làm tiếp");
    }
    let srt = v.xuat_srt()?;
    let con = v.cau_can_dich().len();
    {
        let mut t = tt.lock().unwrap();
        t.srt = Some(srt.clone());
        t.thong_bao = format!(
            "Xong ✓ Phụ đề tiếng Việt: {}{}\nĐang mở phim trong trình xem của app (nút Mở phim để mở lại, Xuất phim ra thư mục... để lưu phim có phụ đề).",
            srt.display(),
            if con > 0 { format!("\n⚠ {con} dòng chưa dịch được (giữ nguyên) – bấm Tạo phụ đề lần nữa để dịch tiếp.") } else { String::new() }
        );
    }
    if std::env::var_os("VIET_HOA_KHONG_MO").is_none() {
        if let Some(p) = &v.phim {
            tt.lock().unwrap().cho_mo = Some((p.duong_dan.clone(), Some(srt.clone())));
        }
    }
    Ok(())
}

impl TrangPhuDePhim {
    /// Nội dung pane "Xóa phụ đề tiếng Anh trong hình phim bằng AI" (video-subtitle-remover, chạy trên card đồ họa).
    fn ve_xoa_chu_anh_noi_dung(&mut self, ui: &mut egui::Ui, ban: bool) {
        ui.label(
            RichText::new(
                "Chỉ cần khi phim có chữ tiếng Anh in cứng trong hình (bấm tắt phụ đề mà chữ vẫn còn). \
AI tìm từng chữ ở phần dưới khung hình rồi vẽ lại nền phía sau – không che, không làm mờ cả dải. \
Xong app dùng phim mới (tên …_khongsub.mp4) cho Mở phim, Xuất phim và Thuyết minh.\n\
Lần đầu app tải công cụ AI khoảng 4–5 GB. Phim 2 tiếng có thể mất 1–3 giờ.",
            )
            .size(12.5)
            .color(crate::kieu::CHU_MO),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Chữ Anh nằm từ");
            if ui
                .add(
                    egui::Slider::new(&mut self.che.tu, 40.0..=95.0)
                        .suffix(" % chiều cao")
                        .fixed_decimals(0),
                )
                .on_hover_text(
                    "Tính từ mép trên khung hình. 70 % = chỉ tìm chữ ở 30 % phía dưới.",
                )
                .changed()
            {
                self.che.luu();
            }
            ui.label("xuống đáy hình");
        });
        ui.add_space(4.0);
        if crate::kieu::cong_tac(
            ui,
            &mut self.che.nhanh,
            "Chế độ nhanh (thử nghiệm): AI dò chữ, chỉ xử lý khung có chữ",
        )
        .changed()
        {
            self.che.luu();
        }
        ui.add_space(6.0);
        let co_phim = self.video_hien_tai().0.is_some();
        ui.horizontal_wrapped(|ui| {
            if crate::kieu::nut_tien_do(
                ui,
                "phu_de_phim",
                "Xóa phụ đề tiếng Anh",
                "Đang xóa",
                crate::kieu::VANG,
                !ban && co_phim,
            ) {
                self.xoa_chu_anh();
            }
            if !crate::xoa_phu_de::da_cai() {
                ui.label(
                    RichText::new("(chưa tải công cụ AI)")
                        .size(12.0)
                        .color(crate::kieu::CHU_MO),
                );
            }
        });
    }

    fn xoa_chu_anh(&mut self) {
        let Some(phim) = self.video_hien_tai().0 else {
            return;
        };
        {
            let mut t = self.tt.lock().unwrap();
            if t.dang_ban {
                return;
            }
            bat_viec_giu_phim(&mut t, "Đang chuẩn bị xóa phụ đề tiếng Anh...");
        }
        let (tt, dung, tu, nhanh) = (
            self.tt.clone(),
            self.dung.clone(),
            self.che.tu,
            self.che.nhanh,
        );
        dung.store(false, Ordering::SeqCst);
        std::thread::spawn(move || {
            let _thuc = duong_dan::GiuMayThuc::moi();
            let (a, b) = (tt.clone(), tt.clone());
            let kq = (|| -> anyhow::Result<PathBuf> {
                let _gpu = crate::ai_local::KhoaLongTieng::vao()?;
                crate::xoa_phu_de::xoa(
                    &phim,
                    tu,
                    nhanh,
                    &dung,
                    &move |s| a.lock().unwrap().thong_bao = s.to_string(),
                    &move |x| b.lock().unwrap().tien = x,
                )
            })();
            let mut t = tt.lock().unwrap();
            t.dang_ban = false;
            match kq {
                Ok(moi) => {
                    t.xong = true;
                    t.thong_bao = format!("Xong ✓ Đã xóa phụ đề tiếng Anh: {}", moi.display());
                    let srt = t
                        .srt
                        .clone()
                        .or_else(|| Some(phim.with_extension("srt")).filter(|s| s.is_file()));
                    if let Some(s) = srt {
                        let _ = std::fs::copy(&s, moi.with_extension("srt"));
                        t.srt = Some(s);
                    }
                    t.phim = Some(moi);
                }
                Err(_) if dung.load(Ordering::SeqCst) => {
                    (t.thong_bao, t.loi) = ("Đã dừng xóa phụ đề.".into(), true)
                }
                Err(e) => (t.thong_bao, t.loi) = (format!("Không xóa được phụ đề: {e}"), true),
            }
            duong_dan::nhat_ky(&format!("Xóa phụ đề Anh: {}", t.thong_bao));
        });
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Cả chuỗi (nghe + dịch offline + .srt): FILE=<audio/video> VIET_HOA_KHONG_MO=1 cargo test --release -- --ignored chuoi_that --nocapture
    #[test]
    #[ignore]
    fn chuoi_that() {
        let f = std::env::var("FILE").unwrap();
        let tt = Arc::new(Mutex::new(Tt::default()));
        chay(&f, false, 1.0, &tt, &Arc::new(AtomicBool::new(false))).unwrap();
        let t = tt.lock().unwrap();
        println!("{}", t.thong_bao);
        let srt = std::fs::read_to_string(t.srt.as_ref().unwrap()).unwrap();
        println!("{}", &srt[..srt.len().min(700)]);
        assert!(srt.contains("-->"));
    }
}
