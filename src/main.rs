#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Việt Hóa – dịch màn hình game Anh→Việt, Việt hóa file game, lồng tiếng, phụ đề phim.

mod ai_local;
mod am_luong;
mod bo_chu_viet;
mod cap_nhat;
mod cau_hinh;
mod che_mau;
mod chon_giong;
mod chup;
mod dich;
mod dich_man_hinh;
mod duong_dan;
mod giao_dien;
mod gioi_tinh_giong;
mod giong_doc;
mod go_viet;
mod kho_kien_thuc;
mod kho_tim;
mod khung_dich;
mod kieu;
mod lop_phu;
mod ocr;
mod phu_de_phim;
mod quan_ly_chup;
mod them_giong;
mod thu_vien_phim;
mod thuyet_minh;
mod tien_trinh;
mod trang_ban_do;
mod trang_bo_chu;
mod trang_clone_giong;
mod trang_giong_mau;
mod trang_kho;
mod trang_long_tieng;
mod trang_phu_de_phim;
mod trang_sao_luu;
mod trang_sua_dich;
mod trang_train_giong;
mod trang_tu_dong;
mod trang_unity;
mod trang_viet_hoa;
mod tu_dong;
mod video_preview;
mod video_studio;
#[allow(dead_code)] // các giai đoạn sau (Việt hóa từng game) sẽ dùng
mod viet_hoa;
mod xoa_phu_de;

use std::sync::mpsc::channel;

use eframe::egui;

fn main() -> eframe::Result<()> {
    unsafe {
        use windows::Win32::UI::HiDpi::*;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // Lỗi nặng ở bất kỳ luồng nào → ghi vào nhật ký (để biết luồng nào chết, vì sao)
    std::panic::set_hook(Box::new(|info| {
        duong_dan::nhat_ky(&format!(
            "LỖI NẶNG ({}): {info}",
            std::thread::current().name().unwrap_or("luồng phụ")
        ));
    }));
    duong_dan::chep_script_nhung();
    let bao_chuyen = duong_dan::chuyen_du_lieu_cu();
    let ch = cau_hinh::CauHinh::nap();
    dich::offline::dat_nguon(&ch.ngon_ngu_nguon);
    let chung = dich_man_hinh::Chung::moi(ch);
    // Tùy chọn khởi động: --dich (bật dịch vùng), --f12 (bật dịch cả màn hình)
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--dich" => chung
                .dang_dich
                .store(true, std::sync::atomic::Ordering::SeqCst),
            "--f12" => chung
                .toan_man
                .store(true, std::sync::atomic::Ordering::SeqCst),
            // Tạo lối tắt trên Desktop rồi thoát
            "--tao-loi-tat" => {
                match duong_dan::tao_loi_tat_desktop() {
                    Ok(p) => duong_dan::nhat_ky(&format!("Đã tạo lối tắt: {}", p.display())),
                    Err(e) => duong_dan::nhat_ky(&format!("Không tạo được lối tắt: {e}")),
                }
                return Ok(());
            }
            _ => {}
        }
    }

    lop_phu::nap_font();
    let (gui, nhan) = channel();
    // Phím tắt → luồng dịch
    let (gui_phim, nhan_phim) = channel();
    lop_phu::khoi_dong(gui_phim);
    {
        let gui = gui.clone();
        std::thread::spawn(move || {
            for p in nhan_phim {
                if gui.send(dich_man_hinh::Lenh::Phim(p)).is_err() {
                    break;
                }
            }
        });
    }
    // Khung dịch: người dùng kéo / đổi cỡ (F11) → luồng dịch lưu cấu hình
    let (gui_khung, nhan_khung) = channel();
    khung_dich::khoi_dong(gui_khung);
    {
        let gui = gui.clone();
        std::thread::spawn(move || {
            for k in nhan_khung {
                if gui.send(dich_man_hinh::Lenh::KhungDoi(k)).is_err() {
                    break;
                }
            }
        });
    }
    {
        let (chung, gui) = (chung.clone(), gui.clone());
        std::thread::spawn(move || dich_man_hinh::chay(chung, nhan, gui));
    }

    let tuy_chon = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Việt Hóa")
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon_128.rgba").to_vec(),
                width: 128,
                height: 128,
            })
            .with_inner_size([1480.0, 880.0])
            .with_min_inner_size([900.0, 560.0]),
        // Không lưu vị trí cửa sổ (từng lưu nhầm lúc thu nhỏ → mở ra 118×152),
        // và mọi thứ của giao diện nằm ở ổ D, không ghi vào %APPDATA%
        persist_window: false,
        persistence_path: Some(duong_dan::du_lieu().join("giao_dien")),
        ..Default::default()
    };
    eframe::run_native(
        "Việt Hóa",
        tuy_chon,
        Box::new(move |cc| Ok(Box::new(giao_dien::App::moi(cc, chung, gui, bao_chuyen)))),
    )
}
