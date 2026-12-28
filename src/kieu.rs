//! Hệ thiết kế giao diện VIỆT HÓA theo phong cách Rerun Studio (rerun-io/rerun `re_ui` dark theme):
//! nền tối trung tính phân tầng (Gray 50..350), đường kẻ hairline 1px, bo góc 6px gọn gàng,
//! mật độ thông tin cao chuẩn ứng dụng PC chuyên nghiệp.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{
    self, epaint, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, TextStyle, Ui, Vec2,
};

// ---------------- Bảng màu Rerun Dark Studio (từ re_ui color_table.ron & dark_theme.ron) ----------------
/// Nền sâu nhất / top bar / bottom bar (Rerun Gray.100)
pub const NEN: Color32 = Color32::from_rgb(13, 13, 13);
/// Nền panel chính (Rerun Gray.150)
pub const NEN_PANEL: Color32 = Color32::from_rgb(20, 20, 22);
/// Nền sidebar trái / inspector phải (Rerun Gray.125)
pub const NEN_BEN: Color32 = Color32::from_rgb(17, 17, 19);
/// Nền khối / card (Rerun Gray.200)
pub const NEN_THE: Color32 = Color32::from_rgb(28, 28, 30);
/// Nền bề mặt nổi / nút thường (Rerun Gray.250)
pub const NEN_NUT: Color32 = Color32::from_rgb(39, 38, 38);
/// Nền nút hover (Rerun Gray.300)
pub const NEN_NUT_HOVER: Color32 = Color32::from_rgb(49, 48, 48);
/// Nền ô nhập (Rerun Gray.50)
pub const NEN_NHAP: Color32 = Color32::from_rgb(11, 11, 12);
/// Đường kẻ phân tách hairline (Rerun divider_stroke #353434)
pub const VIEN: Color32 = Color32::from_rgb(53, 52, 52);
/// Viền control (Rerun control_stroke #434242)
pub const VIEN_NUT: Color32 = Color32::from_rgb(67, 66, 66);

/// Màu chữ phân cấp (Rerun Gray.900 / Gray.700 / Gray.500)
pub const CHU: Color32 = Color32::from_rgb(235, 235, 237);
pub const CHU_PHU: Color32 = Color32::from_rgb(184, 184, 188);
pub const CHU_MO: Color32 = Color32::from_rgb(130, 127, 127);

/// Màu nhấn chức năng (giữ nguyên tên hằng số để tương thích toàn bộ 19 module)
pub const XANH: Color32 = Color32::from_rgb(59, 130, 246);
pub const XANH_SANG: Color32 = Color32::from_rgb(96, 165, 250);
pub const CYAN: Color32 = Color32::from_rgb(56, 189, 248);
pub const TIM: Color32 = Color32::from_rgb(139, 92, 246);
pub const CAM: Color32 = Color32::from_rgb(245, 158, 11);
pub const VANG: Color32 = Color32::from_rgb(234, 179, 8);
pub const XANH_BIEN: Color32 = Color32::from_rgb(56, 189, 248);
pub const OK: Color32 = Color32::from_rgb(34, 197, 94);
pub const LOI: Color32 = Color32::from_rgb(239, 68, 68);
pub const LOI_CHU: Color32 = Color32::from_rgb(248, 113, 113);

pub fn a(c: Color32, alpha: u8) -> Color32 {
    rgba(c.r(), c.g(), c.b(), alpha)
}

// ---------------- cài đặt giao diện ----------------
static ANH_SANG: AtomicBool = AtomicBool::new(true);

fn tep_cai_dat() -> std::path::PathBuf {
    crate::duong_dan::file_du_lieu("giao_dien.json")
}

pub fn nap_cai_dat() {
    if let Some(v) = std::fs::read(tep_cai_dat())
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    {
        ANH_SANG.store(v["anh_sang"].as_bool().unwrap_or(true), Ordering::Relaxed);
    }
}

pub fn anh_sang_bat() -> bool {
    ANH_SANG.load(Ordering::Relaxed)
}

pub fn dat_anh_sang(b: bool) {
    ANH_SANG.store(b, Ordering::Relaxed);
    let _ = std::fs::write(
        tep_cai_dat(),
        serde_json::json!({"anh_sang": b}).to_string(),
    );
}

// ---------------- font + kiểu chung ----------------
pub fn dam_ho() -> FontFamily {
    FontFamily::Name("dam".into())
}
pub fn nhe_ho() -> FontFamily {
    FontFamily::Name("nhe".into())
}

/// Bộ biểu tượng của Windows (Segoe Fluent Icons trên Windows 11, Segoe MDL2 Assets trên Windows 10).
pub fn bieu_tuong_ho() -> FontFamily {
    FontFamily::Name("bieu_tuong".into())
}

/// Một biểu tượng Windows (mã ký tự trong bộ Segoe Fluent Icons / MDL2) cỡ `co`.
pub fn bieu_tuong(ma: char, co: f32) -> RichText {
    RichText::new(ma.to_string())
        .family(bieu_tuong_ho())
        .size(co)
}

/// Đường dẫn file font biểu tượng có trên máy (Windows 11 trước, rồi Windows 10).
pub fn file_font_bieu_tuong() -> Option<std::path::PathBuf> {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let fonts = std::path::PathBuf::from(windir).join("Fonts");
    ["SegoeIcons.ttf", "segmdl2.ttf"]
        .iter()
        .map(|f| fonts.join(f))
        .find(|p| p.is_file())
}

/// Chữ đậm (IBM Plex Sans SemiBold).
pub fn dam(s: impl Into<String>) -> RichText {
    RichText::new(s).family(dam_ho())
}

pub fn ap_dung(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let nhung: [(&str, &[u8]); 5] = [
        (
            "plex",
            include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
        ),
        (
            "plex_dam",
            include_bytes!("../assets/fonts/IBMPlexSans-SemiBold.ttf"),
        ),
        (
            "plex_nhe",
            include_bytes!("../assets/fonts/IBMPlexSans-Light.ttf"),
        ),
        (
            "plex_mono",
            include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
        ),
        (
            "viet",
            include_bytes!("../assets/fonts/BeVietnamPro-Regular.ttf"),
        ),
    ];
    for (ten, b) in nhung {
        f.font_data
            .insert(ten.into(), Arc::new(egui::FontData::from_static(b)));
    }
    let chen = |f: &mut egui::FontDefinitions, ho: FontFamily, ds: &[&str]| {
        let e = f.families.entry(ho).or_default();
        for (i, t) in ds.iter().enumerate() {
            e.insert(i, t.to_string());
        }
    };
    chen(&mut f, FontFamily::Proportional, &["plex", "viet"]);
    chen(
        &mut f,
        FontFamily::Monospace,
        &["plex_mono", "plex", "viet"],
    );
    chen(&mut f, dam_ho(), &["plex_dam", "plex", "viet"]);
    chen(&mut f, nhe_ho(), &["plex_nhe", "plex", "viet"]);

    for ho in [dam_ho(), nhe_ho()] {
        let e = f.families.get_mut(&ho).unwrap();
        for t in ["Hack", "NotoEmoji-Regular", "emoji-icon-font"] {
            if f.font_data.contains_key(t) && !e.contains(&t.to_string()) {
                e.push(t.to_string());
            }
        }
    }

    let mut bt = Vec::new();
    if let Some(b) = file_font_bieu_tuong().and_then(|p| std::fs::read(p).ok()) {
        f.font_data
            .insert("bieu_tuong".into(), Arc::new(egui::FontData::from_owned(b)));
        bt.push("bieu_tuong".to_string());
    }
    bt.extend(["plex".to_string(), "viet".to_string()]);
    f.families.insert(bieu_tuong_ho(), bt);
    ctx.set_fonts(f);

    ctx.style_mut(|s| {
        // Typography mật độ cao chuẩn Rerun Studio
        s.text_styles
            .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        s.text_styles
            .insert(TextStyle::Button, FontId::new(13.5, dam_ho()));
        s.text_styles.insert(
            TextStyle::Small,
            FontId::new(12.5, FontFamily::Proportional),
        );
        s.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        );
        s.text_styles
            .insert(TextStyle::Heading, FontId::new(22.0, dam_ho()));

        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.slider_rail_height = 4.0;
        s.spacing.interact_size = Vec2::new(32.0, 28.0);
        s.spacing.combo_width = 210.0;
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.floating = true;

        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.handle_shape = egui::style::HandleShape::Circle;
        v.panel_fill = NEN_PANEL;
        v.window_fill = Color32::from_rgb(24, 24, 26);
        v.window_stroke = Stroke::new(1.0_f32, VIEN_NUT);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(6);
        v.extreme_bg_color = NEN_NHAP;
        v.faint_bg_color = Color32::from_rgb(24, 24, 26);
        v.override_text_color = Some(CHU);
        v.hyperlink_color = XANH_SANG;
        v.selection.bg_fill = a(XANH, 72);
        v.selection.stroke = Stroke::new(1.0_f32, XANH_SANG);

        let bo = CornerRadius::same(6);
        v.widgets.noninteractive.bg_fill = NEN_THE;
        v.widgets.noninteractive.weak_bg_fill = NEN_THE;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, VIEN);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, CHU);
        v.widgets.noninteractive.corner_radius = bo;

        v.widgets.inactive.bg_fill = NEN_NUT;
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(33, 33, 35);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, VIEN_NUT);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, CHU);
        v.widgets.inactive.corner_radius = bo;

        v.widgets.hovered.bg_fill = NEN_NUT_HOVER;
        v.widgets.hovered.weak_bg_fill = NEN_NUT_HOVER;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(92, 92, 96));
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        v.widgets.hovered.corner_radius = bo;

        v.widgets.active.bg_fill = Color32::from_rgb(58, 58, 62);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(58, 58, 62);
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, XANH_SANG);
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        v.widgets.active.corner_radius = bo;

        v.widgets.open.bg_fill = Color32::from_rgb(44, 44, 48);
        v.widgets.open.weak_bg_fill = Color32::from_rgb(44, 44, 48);
        v.widgets.open.bg_stroke = Stroke::new(1.0_f32, XANH);
        v.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        v.widgets.open.corner_radius = bo;
    });
}

/// Màu nền cửa sổ (Rerun Gray.100).
pub fn mau_nen() -> [f32; 4] {
    [13.0 / 255.0, 13.0 / 255.0, 13.0 / 255.0, 1.0]
}

/// Nền studio tối sạch sẽ; khi bật "ánh sáng nền" chỉ thêm vầng rất nhẹ để giữ chiều sâu tinh tế.
pub fn nen_anh_sang(ctx: &egui::Context) {
    let r = ctx.screen_rect();
    let p = ctx.layer_painter(egui::LayerId::background());
    p.rect_filled(r, 0.0, NEN);
    if !anh_sang_bat() {
        return;
    }
    let (w, h) = (r.width(), r.height());
    let vet = |tam: Pos2, ban_kinh: f32, mau: Color32| {
        let mut m = epaint::Mesh::default();
        m.colored_vertex(tam, mau);
        let n = 36;
        for i in 0..=n {
            let g = i as f32 / n as f32 * std::f32::consts::TAU;
            m.colored_vertex(tam + Vec2::angled(g) * ban_kinh, Color32::TRANSPARENT);
        }
        for i in 1..=n {
            m.add_triangle(0, i as u32, i as u32 + 1);
        }
        p.add(epaint::Shape::mesh(m));
    };
    let at = |fx: f32, fy: f32| Pos2::new(r.left() + w * fx, r.top() + h * fy);
    let b = w.max(h);
    vet(at(0.18, 0.0), b * 0.45, a(mau_vien(), 14));
}

// ---------------- khung & thẻ kiểu Rerun Studio ----------------
static MAU_VIEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xFF3B82F6);

/// Màu nhấn (accent) của nhóm chức năng đang mở.
pub fn dat_mau_vien(c: Color32) {
    MAU_VIEN.store(
        u32::from_be_bytes([c.a(), c.r(), c.g(), c.b()]),
        Ordering::Relaxed,
    );
}

pub fn mau_vien() -> Color32 {
    let [_, r, g, b] = MAU_VIEN.load(Ordering::Relaxed).to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// Khung thẻ phẳng chuẩn Rerun (nền Gray.200, viền 1px Gray.300, bo 6px).
pub fn kinh_khung() -> egui::Frame {
    egui::Frame::NONE
        .fill(NEN_THE)
        .stroke(Stroke::new(1.0_f32, VIEN))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(14))
}

/// Khung cho top bar Rerun (Gray.100).
pub fn khung_thanh_tren() -> egui::Frame {
    egui::Frame::NONE
        .fill(NEN)
        .inner_margin(Margin::symmetric(12, 6))
}

/// Khung cho bottom status bar Rerun (Gray.100).
pub fn khung_thanh_duoi() -> egui::Frame {
    egui::Frame::NONE
        .fill(NEN)
        .inner_margin(Margin::symmetric(14, 5))
}

/// Khung cho sidebar trái / inspector phải Rerun (Gray.125).
pub fn khung_panel_ben() -> egui::Frame {
    egui::Frame::NONE
        .fill(NEN_BEN)
        .inner_margin(Margin::same(10))
}

/// Khung cho vùng làm việc chính Rerun (Gray.150).
pub fn khung_trung_tam() -> egui::Frame {
    egui::Frame::NONE
        .fill(NEN_PANEL)
        .inner_margin(Margin::symmetric(16, 12))
}

/// Header phần (section header) kiểu Rerun cho sidebar/inspector.
pub fn tieu_de_phan(ui: &mut Ui, tieu_de: &str, mau: Color32) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::new(6.0, 6.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.0, mau);
        ui.label(
            dam(tieu_de)
                .size(11.5)
                .color(CHU_MO)
                .extra_letter_spacing(0.8),
        );
    });
}

/// Khối nội dung chuẩn Rerun Studio: tiêu đề gọn + hairline divider + nội dung.
/// Nếu thanh bên yêu cầu cuộn tới khối này thì cuộn tới.
pub fn khoi(ui: &mut Ui, tieu_de: &str, noi: impl FnOnce(&mut Ui)) {
    let accent = mau_vien();
    let r = kinh_khung().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::new(3.0, 15.0), Sense::hover());
            ui.painter().rect_filled(mark, 1.5, accent);
            ui.label(dam(tieu_de).size(14.0).color(CHU));
        });
        ui.add_space(4.0);
        let (line_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line_rect, 0.0, a(VIEN, 180));
        ui.add_space(8.0);
        noi(ui);
    });
    cuon_neu_can(ui, tieu_de, &r.response);
    ui.add_space(10.0);
}

fn cuon_neu_can(ui: &Ui, tieu_de: &str, r: &Response) {
    let id = egui::Id::new("cuon_den");
    let can: Option<String> = ui.ctx().data(|d| d.get_temp(id));
    if let Some(t) = can {
        if tieu_de.to_lowercase().starts_with(&t.to_lowercase()) {
            r.scroll_to_me(Some(egui::Align::Min));
            ui.ctx().data_mut(|d| d.remove::<String>(id));
        }
    }
}

/// Yêu cầu cuộn tới khối có tiêu đề bắt đầu bằng `t` ở khung hình kế tiếp.
pub fn yeu_cau_cuon(ctx: &egui::Context, t: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("cuon_den"), t.to_string()));
}

// ---------------- nút chuẩn Rerun Studio ----------------
/// Biểu tượng (glyph) hợp với nhãn nút.
pub fn icon_cho(nhan: &str) -> &'static str {
    let n = nhan.to_lowercase();
    let co = |k: &[&str]| k.iter().any(|x| n.contains(x));
    if co(&["dừng", "tắt"]) {
        "■"
    } else if co(&["lồng", "giọng", "nghe"]) {
        "🔊"
    } else if co(&["dịch"]) {
        "🌐"
    } else if co(&["cài", "tải", "nhập", "nạp"]) {
        "⬇"
    } else if co(&["xuất", "ghi", "lưu"]) {
        "💾"
    } else if co(&["quét", "tìm", "dò"]) {
        "🔍"
    } else if co(&["tạo", "thuyết", "phụ đề"]) {
        "✨"
    } else if co(&["xử lý", "thêm", "gán"]) {
        "⚙"
    } else if co(&["xóa", "gỡ", "trả"]) {
        "✖"
    } else {
        "▶"
    }
}

fn rong_nut(ui: &Ui, nhan: &str, co_icon: bool) -> f32 {
    let gal = ui
        .painter()
        .layout_no_wrap(nhan.to_string(), FontId::new(13.5, dam_ho()), CHU);
    (gal.size().x + if co_icon { 42.0 } else { 24.0 }).max(88.0)
}

/// Nút hành động chính chuẩn Rerun: phẳng, sắc nét, bo 6px, cao 32px, màu nhấn `mau`.
pub fn pill(ui: &mut Ui, nhan: &str, mau: Color32, bat: bool) -> Response {
    let cao = 32.0;
    let size = Vec2::new(rong_nut(ui, nhan, true), cao);
    let (rect, ph) =
        ui.allocate_exact_size(size, if bat { Sense::click() } else { Sense::hover() });
    let ph = ph.on_hover_cursor(if bat {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    });
    let p = ui.painter();
    let fill = if !bat {
        Color32::from_rgb(30, 30, 32)
    } else if ph.is_pointer_button_down_on() {
        a(mau, 92)
    } else if ph.hovered() {
        a(mau, 64)
    } else {
        a(mau, 40)
    };
    let stroke_col = if !bat {
        VIEN
    } else if ph.has_focus() {
        Color32::WHITE
    } else if ph.hovered() {
        a(mau, 230)
    } else {
        a(mau, 165)
    };
    p.rect_filled(rect, 6.0, fill);
    p.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, stroke_col), StrokeKind::Inside);

    let fg = if bat { CHU } else { CHU_MO };
    p.text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        icon_cho(nhan),
        FontId::new(13.0, FontFamily::Proportional),
        if bat { mau } else { CHU_MO },
    );
    p.text(
        Pos2::new(rect.left() + 27.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        nhan,
        FontId::new(13.5, dam_ho()),
        fg,
    );
    ph
}

/// Nút phụ chuẩn Rerun: nền Gray.250, viền 1px Gray.350, bo 6px, cao 30px.
pub fn pill_phu(ui: &mut Ui, nhan: &str, bat: bool) -> Response {
    let gal = ui
        .painter()
        .layout_no_wrap(nhan.to_string(), FontId::new(13.0, dam_ho()), CHU);
    let size = Vec2::new((gal.size().x + 24.0).max(76.0), 30.0);
    let (rect, ph) =
        ui.allocate_exact_size(size, if bat { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fill = if !bat {
        Color32::from_rgb(26, 26, 28)
    } else if ph.is_pointer_button_down_on() {
        Color32::from_rgb(56, 56, 60)
    } else if ph.hovered() {
        NEN_NUT_HOVER
    } else {
        NEN_NUT
    };
    let stroke_col = if !bat {
        VIEN
    } else if ph.hovered() {
        Color32::from_rgb(95, 95, 100)
    } else {
        VIEN_NUT
    };
    p.rect_filled(rect, 6.0, fill);
    p.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, stroke_col), StrokeKind::Inside);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        nhan,
        FontId::new(13.0, dam_ho()),
        if bat { CHU } else { CHU_MO },
    );
    ph.on_hover_cursor(if bat {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    })
}

/// Nút nguy hiểm chuẩn Rerun: đỏ tinh tế, bo 6px, cao 30px.
pub fn pill_nguy_hiem(ui: &mut Ui, nhan: &str, bat: bool) -> Response {
    let size = Vec2::new(rong_nut(ui, nhan, true), 30.0);
    let (rect, ph) =
        ui.allocate_exact_size(size, if bat { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fill = if !bat {
        Color32::from_rgb(32, 24, 24)
    } else if ph.hovered() {
        a(LOI, 62)
    } else {
        a(LOI, 34)
    };
    p.rect_filled(rect, 6.0, fill);
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0_f32, a(LOI, if bat { 170 } else { 70 })),
        StrokeKind::Inside,
    );
    p.text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        "✖",
        FontId::new(12.0, FontFamily::Proportional),
        LOI_CHU,
    );
    p.text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        nhan,
        FontId::new(13.0, dam_ho()),
        if bat { LOI_CHU } else { CHU_MO },
    );
    ph.on_hover_cursor(if bat {
        egui::CursorIcon::PointingHand
    } else {
        egui::CursorIcon::Default
    })
}

// ---------------- NÚT TIẾN ĐỘ ----------------
/// Nút việc dài chuẩn Rerun Studio: đổ màu tiến độ phẳng từ trái sang phải theo % THẬT.
/// Chờ → "Đang … 37%" → "Xong 100%" / "Lỗi – bấm để xem". Bấm khi đang chạy = dừng.
pub fn nut_tien_do(
    ui: &mut Ui,
    khoa: &'static str,
    nhan: &str,
    dong_tu: &str,
    mau: Color32,
    bat: bool,
) -> bool {
    let id_nut = egui::Id::new(("nut_viec", khoa));
    let dang_cua_nut: Option<String> = ui.ctx().data(|d| d.get_temp(id_nut));
    let la_nut_nay = dang_cua_nut.as_deref() == Some(nhan);
    let th = crate::tien_trinh::tinh_hinh(khoa);
    let ban = th.as_ref().is_some_and(|t| t.dang_ban);
    let hien_xong = th
        .as_ref()
        .and_then(|t| t.xong.as_ref())
        .filter(|x| x.2.elapsed().as_millis() < if x.1 { 6000 } else { 2200 })
        .cloned();

    enum Tt {
        Cho,
        Chay(Option<f32>),
        Xong,
        Loi,
        Khoa,
    }
    let tt = if ban && la_nut_nay {
        Tt::Chay(th.as_ref().and_then(|t| t.tien))
    } else if ban {
        Tt::Khoa
    } else if la_nut_nay && hien_xong.as_ref().is_some_and(|x| x.1) {
        Tt::Loi
    } else if la_nut_nay && hien_xong.is_some() {
        Tt::Xong
    } else {
        Tt::Cho
    };

    let chu = match &tt {
        Tt::Cho | Tt::Khoa => nhan.to_string(),
        Tt::Chay(Some(p)) => format!("{dong_tu}… {:.0}%", p * 100.0),
        Tt::Chay(None) => format!(
            "{dong_tu}… {}",
            dung_mm(th.as_ref().map(|t| t.giay).unwrap_or(0))
        ),
        Tt::Xong => "Xong 100%".to_string(),
        Tt::Loi => "Lỗi – bấm để xem".to_string(),
    };
    let glyph = match tt {
        Tt::Chay(_) => "■",
        Tt::Xong => "✔",
        Tt::Loi => "✖",
        _ => icon_cho(nhan),
    };
    let cao = 34.0;
    let size = Vec2::new(
        rong_nut(ui, &chu, true).max(rong_nut(ui, nhan, true)),
        cao,
    );
    let sense = match tt {
        Tt::Khoa => Sense::hover(),
        _ => Sense::click(),
    };
    let (rect, ph) = ui.allocate_exact_size(
        size,
        if bat || matches!(tt, Tt::Chay(_) | Tt::Loi) {
            sense
        } else {
            Sense::hover()
        },
    );
    let mau_hien = match tt {
        Tt::Xong => OK,
        Tt::Loi => LOI,
        _ => mau,
    };
    let sang = matches!(tt, Tt::Chay(_));
    let hoat = bat || !matches!(tt, Tt::Cho);
    let p = ui.painter();

    let bg = if !hoat {
        Color32::from_rgb(28, 28, 30)
    } else if sang || matches!(tt, Tt::Xong | Tt::Loi) {
        Color32::from_rgb(24, 24, 28)
    } else if ph.hovered() {
        a(mau_hien, 58)
    } else {
        a(mau_hien, 36)
    };
    p.rect_filled(rect, 6.0, bg);

    // phần đổ màu tiến độ phẳng bên trong
    let phan = match tt {
        Tt::Chay(Some(x)) => x.clamp(0.0, 1.0),
        Tt::Xong => 1.0,
        Tt::Loi => th
            .as_ref()
            .and_then(|t| t.tien)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0),
        _ => 0.0,
    };
    if phan > 0.0 {
        let trong = rect.shrink(1.0);
        let w = (trong.width() * phan).max(6.0).min(trong.width());
        let r2 = Rect::from_min_size(trong.min, Vec2::new(w, trong.height()));
        p.rect_filled(r2, 5.0, a(mau_hien, 95));
        if phan < 0.999 {
            p.line_segment(
                [
                    Pos2::new(r2.right(), trong.top() + 3.0),
                    Pos2::new(r2.right(), trong.bottom() - 3.0),
                ],
                Stroke::new(2.0_f32, mau_hien),
            );
        }
    }

    let stroke_col = if ph.has_focus() {
        Color32::WHITE
    } else if sang || matches!(tt, Tt::Xong | Tt::Loi) {
        mau_hien
    } else if hoat {
        a(mau_hien, if ph.hovered() { 230 } else { 160 })
    } else {
        VIEN
    };
    p.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, stroke_col), StrokeKind::Inside);

    p.text(
        Pos2::new(rect.left() + 15.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        glyph,
        FontId::new(13.0, FontFamily::Proportional),
        if hoat { mau_hien } else { CHU_MO },
    );
    p.text(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        chu,
        FontId::new(13.5, dam_ho()),
        if hoat { CHU } else { CHU_MO },
    );

    let mut bam = false;
    if ph.clicked() {
        match tt {
            Tt::Chay(_) => crate::tien_trinh::dung_viec(khoa),
            Tt::Khoa => {}
            _ if bat => {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(id_nut, nhan.to_string()));
                bam = true;
            }
            _ => {}
        }
    }
    if matches!(tt, Tt::Loi) {
        ph.on_hover_text(th.as_ref().map(|t| t.thong_bao.clone()).unwrap_or_default());
    }
    bam
}

pub fn dung_mm(giay: u64) -> String {
    format!("{}:{:02}", giay / 60, giay % 60)
}

// ---------------- công tắc chuẩn Rerun ----------------
/// Công tắc toggle gọn chuẩn studio: `[gạt] nhãn` trên một hàng cao 28px.
pub fn cong_tac(ui: &mut Ui, bat: &mut bool, nhan: &str) -> Response {
    let cao = 28.0;
    let font = FontId::new(13.5, FontFamily::Proportional);
    let track_w = 34.0;
    let track_h = 18.0;
    let pad_trai = 8.0;
    let pad_phai = 10.0;
    let khoang = 8.0;
    let toi_da = ui.available_width().max(180.0);

    let mut chu = nhan.to_string();
    let rong_chu = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_string(), font.clone(), CHU)
            .size()
            .x
    };
    let khung_khac = pad_trai + track_w + khoang + pad_phai;
    while rong_chu(&chu) + khung_khac > toi_da && chu.chars().count() > 8 {
        chu = chu
            .chars()
            .take(chu.chars().count() - 2)
            .collect::<String>()
            .trim_end()
            .to_string();
        if !chu.ends_with('…') {
            chu.push('…');
        } else {
            chu.pop();
            chu.pop();
            chu.push('…');
        }
    }
    let rong = (rong_chu(&chu) + khung_khac).clamp(110.0, toi_da);
    let (rect, mut ph) = ui.allocate_exact_size(Vec2::new(rong, cao), Sense::click());
    if chu != nhan {
        ph = ph.on_hover_text(nhan);
    }
    if ph.clicked() {
        *bat = !*bat;
        ph.mark_changed();
    }
    ph.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *bat, nhan));
    let t = ui.ctx().animate_bool_with_time(ph.id, *bat, 0.12);
    let p = ui.painter();

    let accent = mau_vien();
    let bg = if ph.hovered() {
        Color32::from_rgb(38, 38, 42)
    } else if *bat {
        a(accent, 20)
    } else {
        Color32::from_rgb(24, 24, 26)
    };
    p.rect_filled(rect, 6.0, bg);
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(
            1.0_f32,
            if ph.has_focus() {
                Color32::WHITE
            } else if *bat {
                a(accent, 130)
            } else {
                VIEN
            },
        ),
        StrokeKind::Inside,
    );

    // track gạt bên trái
    let track = Rect::from_min_size(
        Pos2::new(rect.left() + pad_trai, rect.center().y - track_h / 2.0),
        Vec2::new(track_w, track_h),
    );
    let track_fill = if *bat {
        accent
    } else {
        Color32::from_rgb(56, 56, 60)
    };
    p.rect_filled(track, track_h / 2.0, track_fill);
    let knob_r = 6.5;
    let knob_x = track.left() + 9.0 + t * (track_w - 18.0);
    p.circle_filled(Pos2::new(knob_x, track.center().y), knob_r, Color32::WHITE);

    p.text(
        Pos2::new(track.right() + khoang, rect.center().y),
        egui::Align2::LEFT_CENTER,
        chu,
        font,
        if *bat { CHU } else { CHU_PHU },
    );
    ph.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Công tắc nhỏ dùng trong hàng ngang tự xuống dòng.
pub fn cong_tac_nho(ui: &mut Ui, bat: &mut bool, nhan: &str) -> Response {
    cong_tac(ui, bat, nhan)
}

// ---------------- chip chuẩn Rerun ----------------
/// Chip chọn gọn: cao 28px, bo 5px, sắc nét.
pub fn chip(ui: &mut Ui, chon: bool, nhan: &str) -> Response {
    let font = FontId::new(
        13.0,
        if chon {
            dam_ho()
        } else {
            FontFamily::Proportional
        },
    );
    let gal = ui
        .painter()
        .layout_no_wrap(nhan.to_string(), font.clone(), CHU);
    let size = Vec2::new((gal.size().x + 22.0).max(58.0), 28.0);
    let (rect, ph) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let accent = mau_vien();
    let fill = if chon {
        a(accent, 52)
    } else if ph.hovered() {
        NEN_NUT_HOVER
    } else {
        NEN_NUT
    };
    p.rect_filled(rect, 5.0, fill);
    p.rect_stroke(
        rect,
        5.0,
        Stroke::new(1.0_f32, if chon { a(accent, 210) } else { VIEN_NUT }),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        nhan,
        font,
        if chon { CHU } else { CHU_PHU },
    );
    ph.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Nhóm chip chọn một: trả true nếu đổi.
pub fn chip_chon<T: PartialEq + Clone>(ui: &mut Ui, gia_tri: &mut T, ds: &[(T, &str)]) -> bool {
    let mut doi = false;
    ui.horizontal_wrapped(|ui| {
        for (v, nhan) in ds {
            if chip(ui, gia_tri == v, nhan).clicked() && gia_tri != v {
                *gia_tri = v.clone();
                doi = true;
            }
        }
    });
    doi
}

/// Thanh tiến độ nhỏ gọn kiểu Rerun (cao 5px, bo 2.5px) kèm % monospace bên phải.
pub fn thanh_nho(ui: &mut Ui, tien: Option<f32>, mau: Color32) {
    let w = ui.available_width();
    ui.horizontal(|ui| {
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new((w - 46.0).max(40.0), 6.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, 3.0, Color32::from_rgb(42, 42, 46));
        if let Some(t) = tien {
            let r = Rect::from_min_size(rect.min, Vec2::new(rect.width() * t.clamp(0.0, 1.0), 6.0));
            ui.painter().rect_filled(r, 3.0, mau);
            ui.label(
                RichText::new(format!("{:.0}%", t * 100.0))
                    .family(FontFamily::Monospace)
                    .size(11.5)
                    .color(CHU_PHU),
            );
        } else {
            ui.label(RichText::new("…").size(11.5).color(CHU_MO));
        }
    });
}

#[allow(dead_code)]
pub fn bat_dau_chuong() -> Instant {
    Instant::now()
}

/// Màu RGBA (alpha KHÔNG nhân sẵn) → Color32 nhân alpha trong không gian gamma, như CSS.
pub fn rgba(r: u8, g: u8, b: u8, al: u8) -> Color32 {
    let f = |x: u8| ((x as u32 * al as u32 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(f(r), f(g), f(b), al)
}

/// Thanh trượt chuẩn Rerun Studio: nhãn + giá trị monospace ở trên, rãnh 4px + núm tròn ở dưới.
pub fn thanh_truot(
    ui: &mut Ui,
    gia_tri: &mut f64,
    khoang: std::ops::RangeInclusive<f64>,
    nhan: &str,
    dp: usize,
) -> Response {
    let rong = ui.available_width().clamp(210.0, 360.0);
    let cao = 44.0;
    let (rect, mut ph) = ui.allocate_exact_size(Vec2::new(rong, cao), Sense::click_and_drag());
    let (lo, hi) = (*khoang.start(), *khoang.end());
    let rail_l = rect.left() + 12.0;
    let rail_r = rect.right() - 12.0;
    let rail_y = rect.bottom() - 12.0;
    if (ph.dragged() || ph.clicked()) && ph.interact_pointer_pos().is_some() {
        let x = ph.interact_pointer_pos().unwrap().x;
        let t = ((x - rail_l) / (rail_r - rail_l)).clamp(0.0, 1.0) as f64;
        let moi = lo + (hi - lo) * t;
        if (moi - *gia_tri).abs() > f64::EPSILON {
            *gia_tri = moi;
            ph.mark_changed();
        }
    }
    let t = ((*gia_tri - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    let p = ui.painter();
    let accent = mau_vien();

    p.rect_filled(rect, 6.0, Color32::from_rgb(24, 24, 26));
    p.rect_stroke(
        rect,
        6.0,
        Stroke::new(
            1.0_f32,
            if ph.hovered() || ph.dragged() {
                a(accent, 180)
            } else {
                VIEN
            },
        ),
        StrokeKind::Inside,
    );

    p.text(
        Pos2::new(rect.left() + 12.0, rect.top() + 14.0),
        egui::Align2::LEFT_CENTER,
        nhan,
        FontId::new(13.0, dam_ho()),
        CHU,
    );
    p.text(
        Pos2::new(rect.right() - 12.0, rect.top() + 14.0),
        egui::Align2::RIGHT_CENTER,
        format!("{:.*}", dp, gia_tri),
        FontId::new(12.5, FontFamily::Monospace),
        CHU_PHU,
    );

    let rail = Rect::from_min_max(
        Pos2::new(rail_l, rail_y - 2.0),
        Pos2::new(rail_r, rail_y + 2.0),
    );
    p.rect_filled(rail, 2.0, Color32::from_rgb(56, 56, 60));
    let xn = rail_l + (rail_r - rail_l) * t;
    let day = Rect::from_min_max(rail.min, Pos2::new(xn.max(rail_l + 4.0), rail.max.y));
    p.rect_filled(day, 2.0, accent);
    p.circle_filled(Pos2::new(xn, rail_y), 6.0, Color32::WHITE);
    p.circle_stroke(Pos2::new(xn, rail_y), 6.0, Stroke::new(1.5_f32, accent));
    ph.on_hover_cursor(egui::CursorIcon::PointingHand)
}
