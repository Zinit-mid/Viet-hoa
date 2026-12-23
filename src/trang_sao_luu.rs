//! Thẻ "SAO LƯU VIỆT HÓA" (Cài đặt): đóng gói kết quả Việt hóa đã làm thành một file .zip,
//! và nhập lại trên máy khác để chỉ cần bấm Cài vào game. Lõi nằm ở `viet_hoa::sao_luu`.

use crate::duong_dan;
use crate::viet_hoa::sao_luu::{self as sl, ChoChua, KeKhai, Muc};
use crate::viet_hoa::tim_game::{self, LoaiGame};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const KHOA: &str = "sao_luu";

#[derive(Default)]
struct Tt {
    dang: Option<String>,
    thong_bao: String,
    xong: usize,
    tong: usize,
    uoc: Option<Vec<(Muc, usize, u64)>>,
    /// gói đã chọn để nhập, chờ người dùng xác nhận
    cho_nhap: Option<(PathBuf, KeKhai, Vec<String>)>,
}

pub struct TrangSaoLuu {
    chon: [bool; 4],
    tt: Arc<Mutex<Tt>>,
    dung: Arc<Mutex<Arc<AtomicBool>>>,
    da_uoc: bool,
}

impl Default for TrangSaoLuu {
    fn default() -> Self {
        Self {
            chon: [true, true, true, false],
            tt: Default::default(),
            dung: Arc::new(Mutex::new(Arc::new(AtomicBool::new(false)))),
            da_uoc: false,
        }
    }
}

/// Các thư mục `X:\DichGame_LongTieng` đang có trên máy.
fn cac_lv() -> Vec<PathBuf> {
    ('C'..='Z')
        .map(|o| PathBuf::from(format!(r"{o}:\DichGame_LongTieng")))
        .filter(|p| p.is_dir())
        .collect()
}

fn game_tim_thay() -> Vec<tim_game::Game> {
    tim_game::tim_tat_ca()
}

/// Chỗ chứa trên máy này để xuất.
fn cho_xuat() -> ChoChua {
    ChoChua {
        du_lieu: duong_dan::du_lieu(),
        cac_lv: cac_lv(),
        giong_rieng: crate::viet_hoa::clone_giong::kho_giong(),
        desktop: duong_dan::desktop(),
    }
}

/// Chỗ ghi khi nhập: `DichGame_LongTieng` đang có, nếu chưa có thì cạnh game Crimson Desert /
/// Tomb Raider (giống cách app tự tìm khi lồng tiếng), không có game thì ổ Windows.
fn cho_nhap(games: &[tim_game::Game]) -> ChoChua {
    let lv = cac_lv().into_iter().next().unwrap_or_else(|| {
        games
            .iter()
            .find(|g| g.loai() != LoaiGame::Khac)
            .map(|g| crate::viet_hoa::tomb_raider::thu_muc_lam_viec(&g.thu_muc))
            .unwrap_or_else(|| {
                let o = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
                PathBuf::from(format!(r"{o}\DichGame_LongTieng"))
            })
    });
    ChoChua {
        du_lieu: duong_dan::du_lieu(),
        giong_rieng: lv.join("giong_rieng"),
        cac_lv: vec![lv],
        desktop: duong_dan::desktop(),
    }
}

fn dau_game(games: &[tim_game::Game]) -> std::collections::BTreeMap<String, String> {
    games
        .iter()
        .filter(|g| g.loai() == LoaiGame::CrimsonDesert)
        .filter_map(|g| sl::dau_crimson_desert(&g.thu_muc))
        .map(|d| ("crimson_desert".to_string(), d))
        .take(1)
        .collect()
}

fn co(b: u64) -> String {
    let gb = b as f64 / 1073741824.0;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.1} MB", b as f64 / 1048576.0)
    }
}

/// Những điều cần biết trước khi nhập gói (bản app, bản game khác lúc sao lưu).
fn canh_bao(kk: &KeKhai, games: &[tim_game::Game]) -> Vec<String> {
    let mut ds = Vec::new();
    if crate::cap_nhat::moi_hon(&kk.app, env!("CARGO_PKG_VERSION")) {
        ds.push(format!(
            "Gói làm từ app {} mới hơn app này ({}). Nên cập nhật app trước.",
            kk.app,
            env!("CARGO_PKG_VERSION")
        ));
    }
    if let Some(cu) = kk.dau_game.get("crimson_desert") {
        match dau_game(games).get("crimson_desert") {
            Some(nay) if nay != cu => ds.push(
                "Crimson Desert trên máy này khác bản lúc sao lưu (game đã cập nhật chữ). Bản dịch vẫn dùng được: câu mới sẽ hiện ở số \"còn\" để dịch thêm. Gói lồng tiếng DMM có thể lệch vài câu.".into(),
            ),
            None => ds.push("Chưa thấy Crimson Desert trên máy này: cài game trước để kiểm tra bản game, rồi thêm game trong Thư viện game.".into()),
            _ => {}
        }
    }
    ds
}

impl TrangSaoLuu {
    fn dang_ky(&self) {
        let t = self.tt.clone();
        crate::tien_trinh::dang_ky(KHOA, Some(self.dung.clone()), move || {
            let g = t.lock().unwrap();
            crate::tien_trinh::Anh {
                dang_ban: g.dang.is_some(),
                ten: g.dang.clone().unwrap_or_else(|| "Sao lưu Việt hóa".into()),
                thong_bao: g.thong_bao.clone(),
                tien: (g.tong > 0).then(|| g.xong as f32 / g.tong as f32),
                loi: g.thong_bao.starts_with("Lỗi"),
            }
        });
    }

    fn uoc_tinh(&mut self) {
        self.da_uoc = true;
        let tt = self.tt.clone();
        tt.lock().unwrap().uoc = None;
        std::thread::spawn(move || {
            let u = sl::uoc_tinh(&cho_xuat());
            tt.lock().unwrap().uoc = Some(u);
        });
    }

    fn chay(
        &self,
        ten: &str,
        viec: impl FnOnce(&dyn Fn(usize, usize, &str), &AtomicBool) -> Result<String, String>
            + Send
            + 'static,
    ) {
        {
            let mut t = self.tt.lock().unwrap();
            if t.dang.is_some() {
                return;
            }
            t.dang = Some(ten.to_string());
            t.thong_bao = format!("{ten}...");
            t.xong = 0;
            t.tong = 0;
        }
        let dung = Arc::new(AtomicBool::new(false));
        *self.dung.lock().unwrap() = dung.clone();
        let tt = self.tt.clone();
        std::thread::spawn(move || {
            let bao = |xong: usize, tong: usize, s: &str| {
                let mut t = tt.lock().unwrap();
                t.xong = xong;
                t.tong = tong;
                t.thong_bao = format!("{xong}/{tong}: {s}");
            };
            let kq = viec(&bao, &dung);
            let mut t = tt.lock().unwrap();
            t.dang = None;
            t.tong = 0;
            t.thong_bao = match kq {
                Ok(s) => s,
                Err(e) => format!("Lỗi: {e}"),
            };
            duong_dan::nhat_ky(&format!("Sao lưu Việt hóa: {}", t.thong_bao));
        });
    }

    pub fn ve(&mut self, ui: &mut egui::Ui) {
        self.dang_ky();
        if !self.da_uoc {
            self.uoc_tinh();
        }
        let ban = self.tt.lock().unwrap().dang.is_some();
        if ban {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        ui.label(
            RichText::new("Đóng gói những gì đã dịch / lồng tiếng thành một file .zip. Sang máy khác: cài app, cài game, bấm Nhập gói rồi chỉ cần bấm Cài – không phải dịch hay lồng lại. Mã API không được đưa vào gói.")
                .small()
                .weak(),
        );
        let uoc = self.tt.lock().unwrap().uoc.clone();
        let mut tong = 0u64;
        for (i, m) in Muc::TAT_CA.iter().enumerate() {
            let them = match uoc.as_ref().and_then(|u| u.iter().find(|x| x.0 == *m)) {
                Some((_, 0, _)) => "  – chưa có".to_string(),
                Some((_, n, b)) => {
                    if self.chon[i] {
                        tong += b;
                    }
                    format!("  – {n} file, {}", co(*b))
                }
                None => "  – đang tính…".to_string(),
            };
            ui.add_enabled(
                !ban,
                egui::Checkbox::new(&mut self.chon[i], format!("{}{them}", m.ten())),
            );
        }
        ui.horizontal(|ui| {
            if uoc.is_some() {
                ui.label(format!("Gói khoảng {}", co(tong)));
            }
            if ui
                .add_enabled(!ban, egui::Button::new("Tính lại"))
                .clicked()
            {
                self.uoc_tinh();
            }
        });

        ui.horizontal_wrapped(|ui| {
            let chon: Vec<Muc> = Muc::TAT_CA
                .iter()
                .zip(self.chon)
                .filter(|(_, c)| *c)
                .map(|(m, _)| *m)
                .collect();
            if crate::kieu::nut_tien_do(
                ui,
                KHOA,
                "Xuất gói sao lưu...",
                "Đang sao lưu",
                crate::kieu::XANH_BIEN,
                !ban && !chon.is_empty(),
            ) {
                if let Some(ra) = duong_dan::chon_file_luu(
                    "Lưu gói sao lưu Việt hóa (nên để USB / ổ D:, E:)",
                    "VietHoa_SaoLuu.zip",
                    ("Gói zip", &["zip"]),
                    false,
                    "Xuất gói sao lưu Việt hóa",
                ) {
                    self.chay("Đang sao lưu Việt hóa", move |bao, dung| {
                        let games = game_tim_thay();
                        let kk = sl::xuat(
                            &cho_xuat(),
                            &chon,
                            env!("CARGO_PKG_VERSION"),
                            dau_game(&games),
                            &ra,
                            bao,
                            dung,
                        )
                        .map_err(|e| e.to_string())?;
                        duong_dan::mo_explorer(&ra);
                        Ok(format!(
                            "Đã sao lưu {} file ({}) vào {}",
                            kk.so_file,
                            co(kk.tong_byte),
                            ra.display()
                        ))
                    });
                }
            }
            if crate::kieu::nut_tien_do(
                ui,
                KHOA,
                "Nhập gói sao lưu...",
                "Đang nhập",
                crate::kieu::CAM,
                !ban,
            ) {
                if let Some(p) = rfd::FileDialog::new()
                    .set_title("Chọn gói sao lưu Việt hóa")
                    .add_filter("Gói zip", &["zip"])
                    .pick_file()
                {
                    let mut t = self.tt.lock().unwrap();
                    match sl::doc_ke_khai(&p) {
                        Ok(kk) => {
                            let cb = canh_bao(&kk, &game_tim_thay());
                            t.cho_nhap = Some((p, kk, cb));
                        }
                        Err(e) => t.thong_bao = format!("Lỗi: {e}"),
                    }
                }
            }
        });

        let cho = self.tt.lock().unwrap().cho_nhap.clone();
        if let Some((p, kk, cb)) = cho {
            ui.separator();
            ui.label(format!(
                "Gói {}: {} file, {} – làm bằng app {}.",
                p.file_name().unwrap_or_default().to_string_lossy(),
                kk.so_file,
                co(kk.tong_byte),
                kk.app
            ));
            let ten: Vec<&str> = Muc::TAT_CA
                .iter()
                .filter(|m| kk.muc.iter().any(|x| x == m.ma()))
                .map(|m| m.ten())
                .collect();
            for t in ten {
                ui.label(RichText::new(format!("• {t}")).small());
            }
            for c in &cb {
                ui.label(RichText::new(c).color(crate::kieu::VANG));
            }
            ui.label(
                RichText::new("File đang có mà khác sẽ được giữ lại thành *.truoc_nhap.")
                    .small()
                    .weak(),
            );
            ui.horizontal(|ui| {
                if ui.add_enabled(!ban, egui::Button::new("Nhập vào máy này")).clicked() {
                    self.tt.lock().unwrap().cho_nhap = None;
                    self.chay("Đang nhập gói sao lưu", move |bao, dung| {
                        let games = game_tim_thay();
                        let cho = cho_nhap(&games);
                        let kq = sl::nhap(&p, &cho, bao, dung).map_err(|e| e.to_string())?;
                        let mut s = format!(
                            "Đã nhập {} file ({} file giống hệt bỏ qua, {} file cũ giữ thành .truoc_nhap). Lồng tiếng ở {}.",
                            kq.ghi,
                            kq.giong_het,
                            kq.da_giu_cu,
                            cho.cac_lv[0].display()
                        );
                        s += "\nBước tiếp: Thư viện game → chọn game → Cài Việt hóa (Tomb Raider, game khác) hoặc Xuất gói cho DMM (Crimson Desert). Lồng tiếng Crimson Desert: DMM Import file Desktop\\LongTieng_*.zip. Game thêm tay: bấm \"+ Thêm game\" lại vì đường dẫn khác máy cũ.";
                        Ok(s)
                    });
                }
                if ui.button("Hủy").clicked() {
                    self.tt.lock().unwrap().cho_nhap = None;
                }
            });
        }

        let t = self.tt.lock().unwrap();
        if !t.thong_bao.is_empty() {
            let mau = if t.thong_bao.starts_with("Lỗi") {
                crate::kieu::CAM
            } else {
                crate::kieu::CHU_MO
            };
            ui.label(RichText::new(&t.thong_bao).color(mau));
        }
        if t.dang.is_some() && ui.button("Dừng").clicked() {
            self.dung.lock().unwrap().store(true, Ordering::Relaxed);
        }
        drop(t);

        ui.add_space(10.0);
        crate::kieu::khoi(ui, "DỌN RÁC & GIẢI PHÓNG Ổ ĐĨA", |ui| {
            ui.label(
                RichText::new("Xóa an toàn các bộ nhớ đệm & dữ liệu cũ không còn dùng (không ảnh hưởng bản dịch, giọng mẫu hay game).")
                    .small()
                    .weak(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!ban, egui::Button::new("Dọn cache pip (ổ C:)"))
                    .on_hover_text("Xóa %LOCALAPPDATA%\\pip\\cache (thường chiếm 2–10 GB sau khi cài thư viện Python)")
                    .clicked()
                {
                    self.chay("Đang dọn cache pip...", |_, _| {
                        let Some(la) = std::env::var_os("LOCALAPPDATA") else {
                            return Err("Không tìm thấy LOCALAPPDATA".into());
                        };
                        let p = PathBuf::from(la).join("pip").join("cache");
                        if !p.exists() {
                            return Ok("Cache pip đã trống sẵn (0 MB).".into());
                        }
                        let sz = kich_thuoc_tm(&p);
                        std::fs::remove_dir_all(&p).map_err(|e| format!("Xóa lỗi: {e}"))?;
                        Ok(format!("Đã dọn cache pip, giải phóng {} trên ổ C:!", co(sz)))
                    });
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Dọn dữ liệu app cũ (%APPDATA%\\VietHoaGame)"))
                    .on_hover_text("Xóa thư mục %APPDATA%\\VietHoaGame của bản Python cũ (bản hiện tại đã lưu hết ở D:\\Việt hóa\\du_lieu)")
                    .clicked()
                {
                    self.chay("Đang dọn dữ liệu app cũ...", |_, _| {
                        let Some(ad) = std::env::var_os("APPDATA") else {
                            return Err("Không tìm thấy APPDATA".into());
                        };
                        let p = PathBuf::from(ad).join("VietHoaGame");
                        if !p.exists() {
                            return Ok("Không còn thư mục %APPDATA%\\VietHoaGame trên ổ C:.".into());
                        }
                        let sz = kich_thuoc_tm(&p);
                        std::fs::remove_dir_all(&p).map_err(|e| format!("Xóa lỗi: {e}"))?;
                        Ok(format!("Đã xóa dữ liệu app cũ, giải phóng {} trên ổ C:!", co(sz)))
                    });
                }
                if ui
                    .add_enabled(!ban, egui::Button::new("Dọn file tạm trong app"))
                    .on_hover_text("Xóa file *.tam và thư mục tạm bên trong du_lieu của app")
                    .clicked()
                {
                    self.chay("Đang dọn file tạm...", |_, _| {
                        let mut xoa = 0u64;
                        let mut so = 0usize;
                        let mut hang = vec![duong_dan::du_lieu()];
                        while let Some(d) = hang.pop() {
                            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                                let p = e.path();
                                if p.is_dir() {
                                    let ten = e.file_name().to_string_lossy().to_lowercase();
                                    if ten == "tam" || ten == "tmp" {
                                        xoa += kich_thuoc_tm(&p);
                                        if std::fs::remove_dir_all(&p).is_ok() {
                                            so += 1;
                                        }
                                    } else {
                                        hang.push(p);
                                    }
                                } else if p
                                    .extension()
                                    .and_then(|s| s.to_str())
                                    .is_some_and(|s| s.eq_ignore_ascii_case("tam"))
                                {
                                    xoa += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                                    if std::fs::remove_file(&p).is_ok() {
                                        so += 1;
                                    }
                                }
                            }
                        }
                        Ok(format!("Đã dọn {so} mục tạm, giải phóng {}.", co(xoa)))
                    });
                }
            });
        });
    }
}

fn kich_thuoc_tm(p: &std::path::Path) -> u64 {
    let mut tong = 0u64;
    let mut hang = vec![p.to_path_buf()];
    while let Some(d) = hang.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let fp = e.path();
            if fp.is_dir() {
                hang.push(fp);
            } else if let Ok(m) = std::fs::metadata(&fp) {
                tong += m.len();
            }
        }
    }
    tong
}
