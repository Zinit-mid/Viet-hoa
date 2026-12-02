//! Cửa sổ xem thử bằng libmpv, nạp DLL lúc chạy.
use eframe::egui;
use std::{
    cell::RefCell,
    ffi::{c_char, c_void, CString},
    path::{Path, PathBuf},
    rc::Rc,
};
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::{
    Foundation::{FreeLibrary, COLORREF, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW,
        GetStockObject, InvalidateRect, MonitorFromWindow, SelectObject, SetBkMode, SetTextColor,
        BLACK_BRUSH, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DRAW_TEXT_FORMAT,
        DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC,
        MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
        TRANSPARENT,
    },
    System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    },
    UI::HiDpi::GetDpiForWindow,
    UI::Input::KeyboardAndMouse::{
        GetKeyState, ReleaseCapture, SetCapture, SetFocus, VIRTUAL_KEY, VK_CONTROL, VK_DOWN,
        VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_UP,
    },
    UI::WindowsAndMessaging::{
        BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect,
        GetWindowLongPtrW, GetWindowRect, IsWindow, IsWindowVisible, KillTimer, LoadCursorW,
        MoveWindow, RegisterClassW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
        ShowWindow, CS_DBLCLKS, GWL_STYLE, HWND_TOP, IDC_ARROW, SWP_FRAMECHANGED, SWP_NOZORDER,
        SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
        WM_SIZE, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
        WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
    },
};

type Create = unsafe extern "C" fn() -> *mut c_void;
type Init = unsafe extern "C" fn(*mut c_void) -> i32;
type Set = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32;
type Cmd = unsafe extern "C" fn(*mut c_void, *const *const c_char) -> i32;
type Get = unsafe extern "C" fn(*mut c_void, *const c_char, i32, *mut c_void) -> i32;
type End = unsafe extern "C" fn(*mut c_void);
struct Api {
    dll: HMODULE,
    create: Create,
    init: Init,
    set: Set,
    cmd: Cmd,
    get: Get,
    end: End,
}
impl Drop for Api {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.dll);
        }
    }
}
// The existing updater downloads only the EXE. Extract the embedded runtime to a
// versioned directory on first use, without overwriting an older running DLL.
fn runtime_path() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let archive = include_bytes!(concat!(env!("OUT_DIR"), "/mpv-runtime.zip"));
    if archive.is_empty() {
        let base = crate::duong_dan::cong_cu().join("mpv");
        for version in ["runtime-1", "0.6.2"] {
            let root = base.join(version);
            if root.join(".complete").is_file() && root.join("libmpv-2.dll").is_file() {
                return Ok(root.join("libmpv-2.dll"));
            }
        }
        return Ok(exe.with_file_name("libmpv-2.dll"));
    }
    let root = crate::duong_dan::cong_cu()
        .join("mpv")
        .join(env!("CARGO_PKG_VERSION"));
    extract_runtime(&root, archive)
}

fn extract_runtime(root: &Path, archive: &[u8]) -> anyhow::Result<PathBuf> {
    let dll = root.join("libmpv-2.dll");
    let marker = root.join(".complete");
    if marker.is_file() && dll.is_file() {
        return Ok(dll);
    }
    std::fs::create_dir_all(root)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let rel = entry
            .enclosed_name()
            .ok_or_else(|| anyhow::anyhow!("Đường dẫn runtime không an toàn"))?;
        let dest = root.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&dest)?;
        } else {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create(dest)?;
            std::io::copy(&mut entry, &mut out)?;
        }
    }
    anyhow::ensure!(dll.is_file(), "Gói cập nhật thiếu libmpv-2.dll");
    std::fs::write(marker, b"ok")?;
    Ok(dll)
}
fn install_runtime() -> anyhow::Result<()> {
    let root = crate::duong_dan::cong_cu().join("mpv").join("runtime-1");
    if root.join(".complete").is_file() && root.join("libmpv-2.dll").is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(&root)?;
    let url = "https://github.com/Zinit-mid/Viet-hoa/releases/download/v0.6.3/mpv-runtime.zip";
    let api = "https://api.github.com/repos/Zinit-mid/Viet-hoa/releases/tags/v0.6.3";
    let release: serde_json::Value = ureq::get(api)
        .set("User-Agent", "VietHoa-runtime")
        .timeout(std::time::Duration::from_secs(20))
        .call()?
        .into_json()?;
    let asset = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"] == "mpv-runtime.zip"))
        .ok_or_else(|| anyhow::anyhow!("Không tìm thấy thư viện video"))?;
    let size = asset["size"].as_u64().unwrap_or(0);
    anyhow::ensure!(
        size > 0 && size <= 300_000_000,
        "Kích thước thư viện không hợp lệ"
    );
    let part = root.with_extension("zip.part");
    crate::cap_nhat::download_resume(url, &part, size, &|_, _| {})?;
    let expected = ureq::get(&format!("{url}.sha256"))
        .set("User-Agent", "VietHoa-runtime")
        .timeout(std::time::Duration::from_secs(30))
        .call()?
        .into_string()?;
    let output = std::process::Command::new("certutil.exe")
        .arg("-hashfile")
        .arg(&part)
        .arg("SHA256")
        .output()?;
    let matches = String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        line.replace(' ', "")
            .trim()
            .eq_ignore_ascii_case(expected.trim())
    });
    if !output.status.success() || !matches {
        let _ = std::fs::remove_file(&part);
        anyhow::bail!("SHA256 thư viện không khớp hoặc không kiểm tra được");
    }
    let bytes = std::fs::read(&part)?;
    let dll = extract_runtime(&root, &bytes)?;
    if let Err(e) = Api::load_path(&dll) {
        let _ = std::fs::remove_file(root.join(".complete"));
        return Err(e);
    }
    let _ = std::fs::remove_file(part);
    Ok(())
}

impl Api {
    fn load() -> anyhow::Result<Self> {
        Self::load_path(&runtime_path()?)
    }

    fn load_path(path: &Path) -> anyhow::Result<Self> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let dll = unsafe {
            LoadLibraryExW(
                PCWSTR(wide.as_ptr()),
                None,
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
            )
        }
        .map_err(|_| {
            anyhow::anyhow!("Thiếu libmpv-2.dll 64-bit cạnh VietHoa.exe hoặc DLL phụ thuộc.")
        })?;
        let result = (|| -> anyhow::Result<Self> {
            macro_rules! sym {
                ($name:literal,$ty:ty) => {{
                    let p = unsafe { GetProcAddress(dll, PCSTR(concat!($name, "\0").as_ptr())) }
                        .ok_or_else(|| anyhow::anyhow!("Thiếu hàm {}", $name))?;
                    unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(p) }
                }};
            }
            Ok(Self {
                dll,
                create: sym!("mpv_create", Create),
                init: sym!("mpv_initialize", Init),
                set: sym!("mpv_set_option_string", Set),
                cmd: sym!("mpv_command", Cmd),
                get: sym!("mpv_get_property", Get),
                end: sym!("mpv_terminate_destroy", End),
            })
        })();
        if result.is_err() {
            unsafe {
                let _ = FreeLibrary(dll);
            }
        }
        result
    }
}
// ===== Cửa sổ phim + thanh điều khiển kiểu VLC vẽ ngay trong cửa sổ (không cần mở app) =====

/// libmpv + một ngữ cảnh; tắt mpv khi bản sao cuối cùng bị bỏ.
struct Core {
    api: Api,
    ctx: *mut c_void,
}
impl Drop for Core {
    fn drop(&mut self) {
        unsafe { (self.api.end)(self.ctx) };
    }
}
impl Core {
    fn cmd(&self, args: &[&str]) -> anyhow::Result<()> {
        let a = args
            .iter()
            .map(|s| CString::new(*s))
            .collect::<Result<Vec<_>, _>>()?;
        let ptrs: Vec<*const c_char> = a
            .iter()
            .map(|s| s.as_ptr())
            .chain(Some(std::ptr::null()))
            .collect();
        let rc = unsafe { (self.api.cmd)(self.ctx, ptrs.as_ptr()) };
        anyhow::ensure!(rc >= 0, "libmpv báo lỗi {rc}");
        Ok(())
    }
    fn number(&self, key: &str) -> Option<f64> {
        let k = CString::new(key).ok()?;
        let mut n = 0.0f64;
        let rc = unsafe { (self.api.get)(self.ctx, k.as_ptr(), 5, (&mut n as *mut f64).cast()) };
        (rc >= 0 && n.is_finite()).then_some(n)
    }
    fn flag(&self, key: &str) -> Option<bool> {
        let k = CString::new(key).ok()?;
        let mut n = 0i32;
        let rc = unsafe { (self.api.get)(self.ctx, k.as_ptr(), 3, (&mut n as *mut i32).cast()) };
        (rc >= 0).then_some(n != 0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Nut {
    Lui60,
    Lui10,
    Lui3,
    Phat,
    Toi3,
    Toi10,
    Toi60,
    Dung,
    Cham,
    TocThuong,
    Nhanh,
    NhoTieng,
    ToTieng,
    TatTieng,
    PhuDe,
    DoiTieng,
    Chup,
    ToanMan,
}

/// (nút, chữ hiện, chữ dài nhất để tính bề rộng)
const NUT: [(Nut, &str); 18] = [
    (Nut::Lui60, "« 1 phút"),
    (Nut::Lui10, "« 10 giây"),
    (Nut::Lui3, "« 3 giây"),
    (Nut::Phat, "Tạm dừng"),
    (Nut::Toi3, "3 giây »"),
    (Nut::Toi10, "10 giây »"),
    (Nut::Toi60, "1 phút »"),
    (Nut::Dung, "Dừng"),
    (Nut::Cham, "Chậm"),
    (Nut::TocThuong, "1×"),
    (Nut::Nhanh, "Nhanh"),
    (Nut::NhoTieng, "Nhỏ tiếng"),
    (Nut::ToTieng, "To tiếng"),
    (Nut::TatTieng, "Bật tiếng"),
    (Nut::PhuDe, "Hiện phụ đề"),
    (Nut::DoiTieng, "Đổi tiếng"),
    (Nut::Chup, "Chụp ảnh"),
    (Nut::ToanMan, "Thoát toàn màn hình"),
];

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Hcn {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Hcn {
    fn chua(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    fn rect(&self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

/// Bố cục thanh điều khiển (toạ độ tính từ đỉnh thanh): (thanh tua, dòng giờ, các nút, chiều cao thanh).
/// Nút tự xuống dòng khi cửa sổ hẹp nên lúc nào cũng thấy đủ.
fn bo_cuc(rong: i32, s: f32) -> (Hcn, Hcn, Vec<(Hcn, Nut)>, i32) {
    let p = |v: f32| (v * s).round() as i32;
    let le = p(10.0);
    let tua = Hcn {
        x: le,
        y: p(8.0),
        w: (rong - 2 * le).max(p(40.0)),
        h: p(16.0),
    };
    let gio = Hcn {
        x: le,
        y: p(28.0),
        w: (rong - 2 * le).max(p(40.0)),
        h: p(22.0),
    };
    let (cao_nut, cach) = (p(30.0), p(6.0));
    let (mut x, mut y) = (le, p(54.0));
    let mut nut = Vec::new();
    for (n, chu) in NUT {
        let w = p(chu.chars().count() as f32 * 7.6 + 22.0);
        if x + w > rong - le && x > le {
            x = le;
            y += cao_nut + cach;
        }
        nut.push((
            Hcn {
                x,
                y,
                w,
                h: cao_nut,
            },
            n,
        ));
        x += w + cach;
    }
    (tua, gio, nut, y + cao_nut + p(8.0))
}

#[derive(Clone, Copy, Default)]
struct TrangThai {
    pos: f64,
    dur: f64,
    pause: bool,
    vol: f64,
    mute: bool,
    speed: f64,
    sub: bool,
}

struct Phien {
    video: isize,
    core: Rc<Core>,
    tt: TrangThai,
    toan_man: bool,
    mpv_toan_man: bool,
    kieu_cu: isize,
    khung_cu: RECT,
    dang_keo: bool,
}

thread_local! {
    /// cửa sổ phim đang mở (chỉ một), dùng trong hàm xử lý thông điệp của cửa sổ
    static PHIEN: RefCell<Option<Phien>> = const { RefCell::new(None) };
}

fn voi_phien<R>(f: impl FnOnce(&mut Phien) -> R) -> Option<R> {
    PHIEN.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

fn ti_le(h: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(h) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

/// Chiều cao thanh điều khiển theo bề rộng cửa sổ hiện tại.
fn cao_thanh(h: HWND) -> (i32, i32, i32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    let (w, ht) = (rc.right - rc.left, rc.bottom - rc.top);
    let (_, _, _, cao) = bo_cuc(w, ti_le(h));
    (w, ht, cao.min(ht))
}

fn xep(h: HWND) {
    let Some(video) = voi_phien(|p| p.video) else {
        return;
    };
    let (w, ht, cao) = cao_thanh(h);
    unsafe {
        let _ = MoveWindow(HWND(video as *mut c_void), 0, 0, w, (ht - cao).max(0), true);
        let _ = InvalidateRect(Some(h), None, false);
    }
}

fn dat_toan_man(h: HWND, bat: bool) {
    let Some((dang, kieu_cu, khung_cu)) = voi_phien(|p| (p.toan_man, p.kieu_cu, p.khung_cu)) else {
        return;
    };
    if dang == bat {
        return;
    }
    unsafe {
        if bat {
            let kieu = GetWindowLongPtrW(h, GWL_STYLE);
            let mut khung = RECT::default();
            let _ = GetWindowRect(h, &mut khung);
            let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(mon, &mut mi);
            voi_phien(|p| {
                p.toan_man = true;
                p.kieu_cu = kieu;
                p.khung_cu = khung;
            });
            SetWindowLongPtrW(
                h,
                GWL_STYLE,
                (WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN).0 as isize,
            );
            let r = mi.rcMonitor;
            let _ = SetWindowPos(
                h,
                Some(HWND_TOP),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            );
        } else {
            voi_phien(|p| p.toan_man = false);
            SetWindowLongPtrW(h, GWL_STYLE, kieu_cu);
            let r = khung_cu;
            let _ = SetWindowPos(
                h,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_SHOWWINDOW | SWP_NOZORDER,
            );
        }
    }
    xep(h);
}

fn lenh_nut(n: Nut, tt: &TrangThai) -> Vec<Vec<String>> {
    let l = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let tua = |s: &str| vec![l(&["seek", s, "relative+exact"])];
    match n {
        Nut::Lui60 => tua("-60"),
        Nut::Lui10 => tua("-10"),
        Nut::Lui3 => tua("-3"),
        Nut::Toi3 => tua("3"),
        Nut::Toi10 => tua("10"),
        Nut::Toi60 => tua("60"),
        Nut::Phat => vec![l(&["cycle", "pause"])],
        Nut::Dung => vec![l(&["set", "pause", "yes"]), l(&["seek", "0", "absolute"])],
        Nut::Cham => vec![l(&[
            "set",
            "speed",
            &format!("{:.2}", (tt.speed - 0.25).max(0.25)),
        ])],
        Nut::TocThuong => vec![l(&["set", "speed", "1"])],
        Nut::Nhanh => vec![l(&[
            "set",
            "speed",
            &format!("{:.2}", (tt.speed + 0.25).min(4.0)),
        ])],
        Nut::NhoTieng => vec![l(&["add", "volume", "-10"]), l(&["set", "mute", "no"])],
        Nut::ToTieng => vec![l(&["add", "volume", "10"]), l(&["set", "mute", "no"])],
        Nut::TatTieng => vec![l(&["cycle", "mute"])],
        Nut::PhuDe => vec![l(&["cycle", "sub-visibility"])],
        Nut::DoiTieng => vec![l(&["cycle", "audio"])],
        Nut::Chup => vec![l(&["screenshot", "video"])],
        Nut::ToanMan => Vec::new(),
    }
}

fn chay(core: &Core, ds: &[Vec<String>]) {
    for a in ds {
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        let _ = core.cmd(&a);
    }
}

fn bam_nut(h: HWND, n: Nut) {
    let Some((core, tt, fs)) = voi_phien(|p| (p.core.clone(), p.tt, p.toan_man)) else {
        return;
    };
    if n == Nut::ToanMan {
        let _ = core.cmd(&["set", "fullscreen", if fs { "no" } else { "yes" }]);
        voi_phien(|p| p.mpv_toan_man = !fs);
        dat_toan_man(h, !fs);
    } else {
        chay(&core, &lenh_nut(n, &tt));
    }
    cap_nhat(h);
}

/// Đọc trạng thái phim, đồng bộ toàn màn hình (nhấp đúp / F / Esc trên hình), vẽ lại thanh.
fn cap_nhat(h: HWND) {
    let Some(core) = voi_phien(|p| p.core.clone()) else {
        return;
    };
    let tt = TrangThai {
        pos: core.number("time-pos").unwrap_or(0.0),
        dur: core.number("duration").unwrap_or(0.0),
        pause: core.flag("pause").unwrap_or(false),
        vol: core.number("volume").unwrap_or(100.0),
        mute: core.flag("mute").unwrap_or(false),
        speed: core.number("speed").unwrap_or(1.0),
        sub: core.flag("sub-visibility").unwrap_or(true),
    };
    let mpv_fs = core.flag("fullscreen").unwrap_or(false);
    let doi_fs = voi_phien(|p| {
        p.tt = tt;
        if mpv_fs != p.mpv_toan_man {
            p.mpv_toan_man = mpv_fs;
            Some(mpv_fs)
        } else {
            None
        }
    })
    .flatten();
    if let Some(b) = doi_fs {
        dat_toan_man(h, b);
    }
    let (w, ht, cao) = cao_thanh(h);
    let r = RECT {
        left: 0,
        top: ht - cao,
        right: w,
        bottom: ht,
    };
    unsafe {
        let _ = InvalidateRect(Some(h), Some(&r), false);
    }
}

fn tua_theo_chuot(h: HWND, x: i32, chinh_xac: bool) {
    let Some((core, dur)) = voi_phien(|p| (p.core.clone(), p.tt.dur)) else {
        return;
    };
    let (w, _, _) = cao_thanh(h);
    let (tua, _, _, _) = bo_cuc(w, ti_le(h));
    if dur <= 0.0 || tua.w <= 0 {
        return;
    }
    let f = ((x - tua.x) as f64 / tua.w as f64).clamp(0.0, 1.0);
    let _ = core.cmd(&[
        "seek",
        &format!("{:.2}", f * dur),
        if chinh_xac {
            "absolute+exact"
        } else {
            "absolute+keyframes"
        },
    ]);
    voi_phien(|p| p.tt.pos = f * dur);
    cap_nhat(h);
}

fn chu_nut(n: Nut, tt: &TrangThai, fs: bool) -> &'static str {
    match n {
        Nut::Phat if tt.pause => "Phát",
        Nut::Phat => "Tạm dừng",
        Nut::TatTieng if tt.mute => "Bật tiếng",
        Nut::TatTieng => "Tắt tiếng",
        Nut::PhuDe if tt.sub => "Ẩn phụ đề",
        Nut::PhuDe => "Hiện phụ đề",
        Nut::ToanMan if fs => "Thoát toàn màn hình",
        Nut::ToanMan => "Toàn màn hình",
        _ => NUT.iter().find(|x| x.0 == n).map(|x| x.1).unwrap_or(""),
    }
}

fn ve_chu(hdc: HDC, chu: &str, r: &Hcn, canh: DRAW_TEXT_FORMAT) {
    let mut w: Vec<u16> = chu.encode_utf16().collect();
    let mut rc = r.rect();
    unsafe {
        DrawTextW(
            hdc,
            &mut w,
            &mut rc,
            canh | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
}

fn to(hdc: HDC, r: &Hcn, mau: COLORREF) {
    unsafe {
        let b = CreateSolidBrush(mau);
        FillRect(hdc, &r.rect(), b);
        let _ = DeleteObject(b.into());
    }
}

fn ve_thanh(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(h, &mut ps) };
    let (w, ht, cao) = cao_thanh(h);
    let s = ti_le(h);
    let (tt, fs) = voi_phien(|p| (p.tt, p.toan_man)).unwrap_or_default();
    unsafe {
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, w.max(1), cao.max(1));
        let cu = SelectObject(mem, bmp.into());
        to(
            mem,
            &Hcn {
                x: 0,
                y: 0,
                w,
                h: cao,
            },
            COLORREF(0x001E1A18),
        );
        let (tua, gio, nut, _) = bo_cuc(w, s);
        to(mem, &tua, COLORREF(0x00504640));
        if tt.dur > 0.0 {
            let da = ((tt.pos / tt.dur).clamp(0.0, 1.0) * tua.w as f64) as i32;
            to(mem, &Hcn { w: da, ..tua }, COLORREF(0x00008CFF));
            let nub = (6.0 * s) as i32;
            to(
                mem,
                &Hcn {
                    x: tua.x + da - nub / 2,
                    y: tua.y - nub / 2,
                    w: nub,
                    h: tua.h + nub,
                },
                COLORREF(0x00FFFFFF),
            );
        }
        let font = CreateFontW(
            -((15.0 * s) as i32),
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let font_cu = SelectObject(mem, font.into());
        SetBkMode(mem, TRANSPARENT);
        SetTextColor(mem, COLORREF(0x00F0F0F0));
        ve_chu(
            mem,
            &format!(
                "{} / {}      Tốc độ {:.2}×      Âm lượng {:.0}%{}{}",
                gio_phim(tt.pos),
                gio_phim(tt.dur),
                tt.speed,
                tt.vol,
                if tt.mute {
                    " (đang tắt tiếng)"
                } else {
                    ""
                },
                if tt.pause {
                    "      ĐANG TẠM DỪNG"
                } else {
                    ""
                }
            ),
            &gio,
            DT_LEFT,
        );
        ve_chu(
            mem,
            "Phím: cách = phát/dừng • ←/→ = 10 giây • ↑/↓ = âm lượng • F = toàn màn hình",
            &gio,
            DT_RIGHT,
        );
        for (r, n) in &nut {
            let noi_bat = matches!(n, Nut::Phat) || (matches!(n, Nut::TatTieng) && tt.mute);
            to(
                mem,
                r,
                if noi_bat {
                    COLORREF(0x00007ACC)
                } else {
                    COLORREF(0x00403835)
                },
            );
            ve_chu(mem, chu_nut(*n, &tt, fs), r, DT_CENTER);
        }
        let _ = BitBlt(hdc, 0, ht - cao, w, cao, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, font_cu);
        SelectObject(mem, cu);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(h, &ps);
    }
}

fn gio_phim(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn xy(lp: LPARAM) -> (i32, i32) {
    let v = lp.0 as u32;
    ((v & 0xFFFF) as i16 as i32, (v >> 16) as i16 as i32)
}

const HEN_GIO: usize = 1;

/// Cửa sổ con để libmpv vẽ hình vào (thanh điều khiển nằm dưới, ngoài cửa sổ này).
unsafe extern "system" fn vung_hinh_wndproc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

// Giữ cửa sổ sống tới khi libmpv nhả cửa sổ vẽ con: đóng = ẩn, Preview tự dọn.
unsafe extern "system" fn video_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            dat_toan_man(hwnd, false);
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return LRESULT(0);
        }
        WM_SIZE => {
            xep(hwnd);
            return LRESULT(0);
        }
        WM_TIMER if wp.0 == HEN_GIO => {
            cap_nhat(hwnd);
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            ve_thanh(hwnd);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = xy(lp);
            let (w, ht, cao) = cao_thanh(hwnd);
            let (tua, _, nut, _) = bo_cuc(w, ti_le(hwnd));
            let y = y - (ht - cao);
            unsafe {
                let _ = SetFocus(Some(hwnd));
            }
            let vung_tua = Hcn {
                y: tua.y - tua.h,
                h: tua.h * 3,
                ..tua
            };
            if vung_tua.chua(x, y) {
                voi_phien(|p| p.dang_keo = true);
                unsafe {
                    SetCapture(hwnd);
                }
                tua_theo_chuot(hwnd, x, false);
            } else if let Some((_, n)) = nut.iter().find(|(r, _)| r.chua(x, y)) {
                bam_nut(hwnd, *n);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if voi_phien(|p| p.dang_keo).unwrap_or(false) {
                tua_theo_chuot(hwnd, xy(lp).0, false);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if voi_phien(|p| std::mem::take(&mut p.dang_keo)).unwrap_or(false) {
                unsafe {
                    let _ = ReleaseCapture();
                }
                tua_theo_chuot(hwnd, xy(lp).0, true);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let len = ((wp.0 >> 16) as u16 as i16) > 0;
            bam_nut(hwnd, if len { Nut::ToTieng } else { Nut::NhoTieng });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let phim = (wp.0 & 0xFFFF) as u16;
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let n = match VIRTUAL_KEY(phim) {
                VK_SPACE => Some(Nut::Phat),
                VK_LEFT if ctrl => Some(Nut::Lui60),
                VK_LEFT if shift => Some(Nut::Lui3),
                VK_LEFT => Some(Nut::Lui10),
                VK_RIGHT if ctrl => Some(Nut::Toi60),
                VK_RIGHT if shift => Some(Nut::Toi3),
                VK_RIGHT => Some(Nut::Toi10),
                VK_UP => Some(Nut::ToTieng),
                VK_DOWN => Some(Nut::NhoTieng),
                VK_ESCAPE => {
                    if voi_phien(|p| p.toan_man).unwrap_or(false) {
                        Some(Nut::ToanMan)
                    } else {
                        None
                    }
                }
                k if k.0 == u16::from(b'F') => Some(Nut::ToanMan),
                k if k.0 == u16::from(b'M') => Some(Nut::TatTieng),
                k if k.0 == u16::from(b'V') => Some(Nut::PhuDe),
                k if k.0 == u16::from(b'B') => Some(Nut::DoiTieng),
                k if k.0 == u16::from(b'S') => Some(Nut::Chup),
                k if k.0 == 0xDB => Some(Nut::Cham),
                k if k.0 == 0xDD => Some(Nut::Nhanh),
                k if k.0 == 0xBB => Some(Nut::TocThuong),
                _ => None,
            };
            if let Some(n) = n {
                bam_nut(hwnd, n);
                return LRESULT(0);
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

struct Player {
    core: Option<Rc<Core>>,
    window: HWND,
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.window), HEN_GIO);
        }
        let cu = PHIEN.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.take()));
        drop(cu);
        // tắt mpv trước rồi mới hủy cửa sổ nó đang vẽ vào
        drop(self.core.take());
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}
impl Player {
    fn new() -> anyhow::Result<Self> {
        Self::new_with_api(Api::load()?)
    }

    fn new_with_api(api: Api) -> anyhow::Result<Self> {
        let instance = unsafe { GetModuleHandleW(None)? };
        let ctx = unsafe { (api.create)() };
        anyhow::ensure!(!ctx.is_null(), "Không khởi tạo được libmpv");
        let core = Rc::new(Core { api, ctx });
        let (lop, lop_hinh) = (w!("VietHoaVideoHost"), w!("VietHoaVideoArea"));
        unsafe {
            RegisterClassW(&WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(video_wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: lop,
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(vung_hinh_wndproc),
                hInstance: instance.into(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: lop_hinh,
                ..Default::default()
            });
        }
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                lop,
                w!("Việt Hóa - Xem video"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                80,
                60,
                1280,
                820,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }?;
        let video = match unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                lop_hinh,
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                1280,
                700,
                Some(window),
                None,
                Some(instance.into()),
                None,
            )
        } {
            Ok(v) => v,
            Err(e) => {
                unsafe {
                    let _ = DestroyWindow(window);
                }
                return Err(e.into());
            }
        };
        PHIEN.with(|p| {
            *p.borrow_mut() = Some(Phien {
                video: video.0 as isize,
                core: core.clone(),
                tt: TrangThai {
                    vol: 100.0,
                    speed: 1.0,
                    sub: true,
                    ..Default::default()
                },
                toan_man: false,
                mpv_toan_man: false,
                kieu_cu: 0,
                khung_cu: RECT::default(),
                dang_keo: false,
            })
        });
        let p = Self {
            core: Some(core),
            window,
        };
        xep(window);
        unsafe {
            let _ = ShowWindow(window, SW_SHOW);
            // đưa cửa sổ phim lên trên cùng (không để chìm sau cửa sổ app)
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
            SetTimer(Some(window), HEN_GIO, 250, None);
        }
        let nhat_ky = crate::duong_dan::du_lieu().join("tam").join("mpv.log");
        let _ = std::fs::create_dir_all(nhat_ky.parent().unwrap_or(Path::new(".")));
        for (k, v) in [
            ("wid", (video.0 as usize).to_string()),
            ("config", "no".into()),
            ("sub-auto", "no".into()),
            // giải mã bằng CPU để bộ lọc xóa chữ Anh luôn ăn (giải mã phần cứng bỏ qua bộ lọc)
            ("hwdec", "no".into()),
            ("keep-open", "yes".into()),
            ("sub-codepage", "UTF-8".into()),
            ("sub-font-size", "38".into()),
            ("sub-margin-y", "12".into()),
        ] {
            let k = CString::new(k)?;
            let v = CString::new(v)?;
            anyhow::ensure!(
                unsafe { (p.api().set)(p.ctx(), k.as_ptr(), v.as_ptr()) } >= 0,
                "Không đặt được tùy chọn mpv"
            );
        }
        // tùy chọn không bắt buộc: phím/chuột trên hình của mpv, tiếng luôn bật, nhật ký để dò lỗi
        for (k, v) in [
            ("input-default-bindings", "yes".to_string()),
            ("input-vo-keyboard", "yes".into()),
            ("osc", "no".into()),
            ("osd-level", "1".into()),
            ("volume-max", "200".into()),
            ("volume", "100".into()),
            ("mute", "no".into()),
            ("aid", "auto".into()),
            ("audio-fallback-to-null", "no".into()),
            ("screenshot-format", "png".into()),
            ("log-file", nhat_ky.to_string_lossy().into_owned()),
            ("msg-level", "all=info".into()),
        ] {
            let k = CString::new(k)?;
            let v = CString::new(v)?;
            unsafe { (p.api().set)(p.ctx(), k.as_ptr(), v.as_ptr()) };
        }
        anyhow::ensure!(
            unsafe { (p.api().init)(p.ctx()) } >= 0,
            "Không khởi động được libmpv"
        );
        Ok(p)
    }
    fn core(&self) -> &Core {
        self.core.as_deref().expect("mpv đang chạy")
    }
    fn api(&self) -> &Api {
        &self.core().api
    }
    fn ctx(&self) -> *mut c_void {
        self.core().ctx
    }
    fn cmd(&self, args: &[&str]) -> anyhow::Result<()> {
        self.core().cmd(args)
    }
    fn number(&self, key: &str) -> Option<f64> {
        self.core().number(key)
    }
    fn flag(&self, key: &str) -> Option<bool> {
        self.core().flag(key)
    }
}

#[cfg(test)]
mod bo_cuc_tests {
    use super::*;

    #[test]
    fn nut_xuong_dong_khi_hep_va_khong_tran() {
        for rong in [480, 800, 1280, 1920, 3440] {
            for s in [1.0f32, 1.5] {
                let (tua, _, nut, cao) = bo_cuc(rong, s);
                assert_eq!(nut.len(), NUT.len());
                assert!(tua.w > 0);
                for (r, _) in &nut {
                    assert!(r.x + r.w <= rong - 9 || r.x == (10.0 * s).round() as i32);
                    assert!(r.y + r.h <= cao);
                }
            }
        }
        // cửa sổ rộng: một hàng nút; hẹp: nhiều hàng
        assert!(bo_cuc(3440, 1.0).3 < bo_cuc(600, 1.0).3);
    }
}

pub struct Preview {
    player: Option<Player>,
    video: Option<PathBuf>,
    sub: Option<PathBuf>,
    error: String,
    delay: i32,
    /// lệch tiếng (ms): dương = tiếng chậm lại, âm = tiếng sớm hơn
    audio_delay: i32,
    auto: bool,
    pending: bool,
    runtime_job: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    /// che hẳn chữ phụ đề tiếng Anh dính sẵn trong hình (chỉ khi có phụ đề Việt)
    pub che_bat: bool,
    /// dải che (từ % → đến %, nhòe hay đen)
    pub che: crate::phu_de_phim::Che,
    /// hiện khung đỏ quanh dải che để căn cho trúng chữ Anh
    xem_khung: bool,
    che_da: (bool, crate::phu_de_phim::Che, bool),
    /// phụ đề đã nạp vào trình xem
    sub_da_nap: bool,
    /// phim chờ mở khi thư viện video cài xong
    mo_sau: Option<(PathBuf, Option<PathBuf>)>,
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            player: None,
            video: None,
            sub: None,
            error: String::new(),
            delay: 0,
            audio_delay: 0,
            auto: false,
            pending: false,
            runtime_job: None,
            che_bat: true,
            che: crate::phu_de_phim::Che::doc(),
            xem_khung: false,
            che_da: (false, crate::phu_de_phim::Che::default(), false),
            sub_da_nap: false,
            mo_sau: None,
        }
    }
}

/// Giây → "1:02:03" / "2:03".
fn gio(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Phím tắt giống VLC khi cửa sổ app đang được chọn (trên cửa sổ phim thì dùng phím của mpv).
fn phim_tat(i: &egui::InputState) -> Vec<Vec<String>> {
    let mut v: Vec<Vec<&str>> = Vec::new();
    let m = i.modifiers;
    let buoc = if m.ctrl {
        "60"
    } else if m.shift {
        "3"
    } else if m.alt {
        "1"
    } else {
        "10"
    };
    if i.key_pressed(egui::Key::Space) {
        v.push(vec!["cycle", "pause"]);
    }
    if i.key_pressed(egui::Key::ArrowLeft) {
        v.push(vec!["seek", "-", "relative+exact"]);
    }
    if i.key_pressed(egui::Key::ArrowRight) {
        v.push(vec!["seek", "+", "relative+exact"]);
    }
    if i.key_pressed(egui::Key::ArrowUp) {
        v.push(vec!["add", "volume", "5"]);
    }
    if i.key_pressed(egui::Key::ArrowDown) {
        v.push(vec!["add", "volume", "-5"]);
    }
    for (k, a) in [
        (egui::Key::M, vec!["cycle", "mute"]),
        (egui::Key::F, vec!["cycle", "fullscreen"]),
        (egui::Key::Escape, vec!["set", "fullscreen", "no"]),
        (egui::Key::OpenBracket, vec!["multiply", "speed", "0.9"]),
        (egui::Key::CloseBracket, vec!["multiply", "speed", "1.1"]),
        (egui::Key::Equals, vec!["set", "speed", "1"]),
        (egui::Key::E, vec!["frame-step"]),
        (egui::Key::V, vec!["cycle", "sub-visibility"]),
        (egui::Key::B, vec!["cycle", "audio"]),
        (egui::Key::L, vec!["ab-loop"]),
    ] {
        if i.key_pressed(k) && !m.ctrl {
            v.push(a);
        }
    }
    v.into_iter()
        .map(|a| {
            a.into_iter()
                .map(|x| match x {
                    "-" => format!("-{buoc}"),
                    "+" => buoc.to_string(),
                    x => x.to_string(),
                })
                .collect()
        })
        .collect()
}

impl Preview {
    /// Che chữ Anh trong dải đã chọn (cần tắt giải mã phần cứng để bộ lọc ăn), tắt phụ đề phụ.
    fn ap_che(&mut self) {
        self.che_da = (self.che_bat, self.che, self.xem_khung);
        let Some(p) = &self.player else { return };
        let mut loc = Vec::new();
        if self.che_bat && self.sub.is_some() {
            loc.push(crate::phu_de_phim::loc_che(&self.che));
        }
        if self.xem_khung {
            let (t, d) = self.che.ti_le();
            loc.push(format!(
                "drawbox=x=0:y=ih*{t:.3}:w=iw:h=ih*{:.3}:color=red:t=4",
                d - t
            ));
        }
        let vf = if loc.is_empty() {
            String::new()
        } else {
            // %độ dài% = chuỗi nguyên văn, mpv không tách dấu phẩy / ngoặc bên trong bộ lọc
            let g = loc.join(",");
            format!("lavfi=graph=%{}%{g}", g.len())
        };
        let _ = p.cmd(&["set", "hwdec", "no"]);
        // phụ đề Anh có sẵn trong file (mkv) không hiện cùng lúc với phụ đề Việt
        let _ = p.cmd(&["set", "secondary-sid", "no"]);
        if let Err(e) = p.cmd(&["set", "vf", &vf]) {
            self.error = format!("Không che được chữ Anh: {e}");
        }
    }

    /// Ghi phụ đề .ass (chữ Việt nằm trong dải che nếu bật) và trả đường dẫn; file khác .srt dùng nguyên.
    fn ghi_ass(&mut self) -> anyhow::Result<PathBuf> {
        let s = self
            .sub
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Chưa chọn phụ đề"))?;
        let la_srt = s.extension().is_some_and(|e| e.eq_ignore_ascii_case("srt"));
        if !la_srt {
            return Ok(s);
        }
        let data = std::fs::read(&s)?;
        let text = std::str::from_utf8(&data)?;
        anyhow::ensure!(!text.trim().is_empty(), "Phụ đề trống");
        let dir = crate::duong_dan::du_lieu().join("tam");
        std::fs::create_dir_all(&dir)?;
        let out = dir.join("phu_de_xem.ass");
        let day = self.che_bat.then(|| self.che.ti_le().1 * 100.0);
        std::fs::write(&out, crate::phu_de_phim::srt_sang_ass(text, day))?;
        Ok(out)
    }

    /// Mở phim bằng trình xem của app. Thiếu thư viện video thì tự tải rồi mở; lỗi khác thì mở bằng
    /// trình phát có sẵn trên máy.
    pub fn mo(&mut self, p: &Path, s: Option<&Path>) {
        self.mo_thu(p, s, true);
    }

    fn mo_thu(&mut self, p: &Path, s: Option<&Path>, cho_cai: bool) {
        self.error.clear();
        let loi = match self.open(p, s) {
            Ok(()) => {
                self.mo_sau = None;
                return;
            }
            Err(e) => e,
        };
        if cho_cai && p.is_file() && Api::load().is_err() {
            self.mo_sau = Some((p.to_owned(), s.map(Path::to_owned)));
            self.bat_dau_cai();
            self.error = "Đang tải thư viện video (chỉ lần đầu), xong sẽ tự mở phim…".into();
            return;
        }
        self.error = format!("{loi} – đang mở bằng trình phát khác.");
        crate::phu_de_phim::mo_phim(p, s);
    }

    fn bat_dau_cai(&mut self) {
        if self.runtime_job.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.runtime_job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(install_runtime().map_err(|e| e.to_string()));
        });
    }

    fn poll_job(&mut self) {
        let Some(rx) = self.runtime_job.as_ref() else {
            return;
        };
        let kq = rx.try_recv();
        let xong = match kq {
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("Tải thư viện bị gián đoạn.".to_string()),
        };
        self.runtime_job = None;
        match (xong, self.mo_sau.take()) {
            (Ok(()), Some((p, s))) => self.mo_thu(&p, s.as_deref(), false),
            (Ok(()), None) => self.error = "Đã cài thư viện. Hãy mở video.".into(),
            (Err(e), Some((p, s))) => {
                self.error = format!("{e} – đang mở bằng trình phát khác.");
                crate::phu_de_phim::mo_phim(&p, s.as_deref());
            }
            (Err(e), None) => self.error = e,
        }
    }

    fn open(&mut self, p: &Path, s: Option<&Path>) -> anyhow::Result<()> {
        self.player = None;
        anyhow::ensure!(p.is_file(), "Không tìm thấy video");
        let player = Player::new()?;
        player.cmd(&[
            "loadfile",
            p.to_str()
                .ok_or_else(|| anyhow::anyhow!("Đường dẫn không hợp lệ"))?,
            "replace",
        ])?;
        // ảnh chụp lưu cạnh phim
        if let Some(d) = p.parent().and_then(Path::to_str) {
            let _ = player.cmd(&["set", "screenshot-directory", d]);
        }
        self.player = Some(player);
        self.video = Some(p.to_owned());
        self.delay = 0;
        self.audio_delay = 0;
        self.sub = s.map(Path::to_owned).or_else(|| {
            if self.auto {
                ["srt", "ass", "ssa", "vtt"]
                    .iter()
                    .map(|e| p.with_extension(e))
                    .find(|p| p.is_file())
            } else {
                None
            }
        });
        self.pending = self.sub.is_some();
        self.sub_da_nap = false;
        Ok(())
    }
    fn load_sub(&mut self) -> anyhow::Result<()> {
        let f = self.ghi_ass()?;
        let p = self
            .player
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Chưa mở video"))?;
        p.cmd(&[
            "sub-add",
            f.to_str()
                .ok_or_else(|| anyhow::anyhow!("Đường dẫn không hợp lệ"))?,
            "select",
        ])?;
        self.sub_da_nap = true;
        self.ap_che();
        Ok(())
    }
    pub fn seek(&mut self, ms: u64) {
        if let Some(p) = &self.player {
            if let Err(e) = p.cmd(&["seek", &(ms as f64 / 1000.0).to_string(), "absolute+exact"]) {
                self.error = e.to_string();
            }
        }
    }
    pub fn poll_close(&mut self, ctx: &egui::Context) {
        self.poll_job();
        if self.runtime_job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // nạp phụ đề ngay khi phim đã mở xong (làm ở đây để chạy cả khi mở từ trang Phụ đề phim)
        if self.pending
            && self
                .player
                .as_ref()
                .and_then(|p| p.number("duration"))
                .is_some()
        {
            self.pending = false;
            if let Err(e) = self.load_sub() {
                self.error = e.to_string();
            }
        }
        if self.player.is_some() && self.che_da != (self.che_bat, self.che, self.xem_khung) {
            let doi_day = self.che_da.0 != self.che_bat || self.che_da.1.den != self.che.den;
            self.che.luu();
            if self.sub_da_nap && doi_day {
                // viết lại .ass để chữ Việt dời theo dải che, rồi nạp lại
                if self.ghi_ass().is_ok() {
                    if let Some(p) = &self.player {
                        let _ = p.cmd(&["sub-reload"]);
                    }
                }
            }
            self.ap_che();
        }
        if let Some(p) = &self.player {
            if !unsafe { IsWindow(Some(p.window)) }.as_bool()
                || !unsafe { IsWindowVisible(p.window) }.as_bool()
            {
                self.player = None;
                self.pending = false;
                self.sub_da_nap = false;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }
    fn runtime_ui(&mut self, ui: &mut egui::Ui) {
        if self.runtime_job.is_some() {
            ui.label("Đang tải và cài thư viện video…");
            return;
        }
        if ui.button("Tải thư viện video (chỉ cần một lần)").clicked() {
            self.bat_dau_cai();
        }
    }

    /// Ô chỉnh che chữ phụ đề tiếng Anh (dùng chung cho trang Video và trang Phụ đề phim).
    pub fn ve_che(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.che_bat,
            "Ẩn hẳn phụ đề tiếng Anh dính sẵn trong phim, chỉ hiện tiếng Việt (khi xem và khi xuất)",
        );
        if !self.che_bat {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Cách bỏ chữ Anh:");
            ui.radio_value(&mut self.che.kieu, 0, "Chỉ xóa nét chữ (giữ nguyên phim)");
            ui.radio_value(&mut self.che.kieu, 1, "Làm nhòe cả dải");
            ui.radio_value(&mut self.che.kieu, 2, "Dải đen");
        });
        egui::CollapsingHeader::new("Chỉnh vùng có chữ Anh (chỉ khi chữ Anh vẫn còn)")
            .id_salt("che_chu_anh_nang_cao")
            .show(ui, |ui| {
                ui.checkbox(
                    &mut self.xem_khung,
                    "Tạm hiện khung đỏ quanh vùng tìm chữ Anh (tắt đi khi xem)",
                );
                ui.add(egui::Slider::new(&mut self.che.tu, 40.0..=97.0).text("từ % chiều cao"));
                ui.add(egui::Slider::new(&mut self.che.den, 45.0..=100.0).text("đến % chiều cao"));
                if ui.button("Đặt lại mặc định").clicked() {
                    self.che = crate::phu_de_phim::Che::default();
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "App chỉ xóa đúng nét chữ trắng/vàng có viền tối trong vùng này, phần phim                              khác giữ nguyên. Nếu chữ Anh nằm cao hơn, kéo thanh \"từ\" xuống thấp hơn. \
                             Cài đặt được nhớ cho lần sau.",
                        )
                        .small()
                        .weak(),
                    )
                    .wrap(),
                );
            });
        if self.che.den < self.che.tu + 3.0 {
            self.che.den = (self.che.tu + 3.0).min(100.0);
        }
    }

    pub fn ve(&mut self, ui: &mut egui::Ui, video: Option<&Path>, sub: Option<&Path>) {
        ui.separator();
        ui.heading("Xem thử video");
        self.poll_close(ui.ctx());
        self.runtime_ui(ui);
        ui.checkbox(&mut self.auto, "Tự tìm phụ đề cùng tên");
        self.ve_che(ui);
        let mut open = None;
        let mut lenh: Vec<Vec<String>> = Vec::new();
        let l = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if self.player.is_some() && !ui.ctx().wants_keyboard_input() {
            lenh.extend(ui.input(phim_tat));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(video.is_some(), egui::Button::new("Xem thử video hiện tại"))
                .clicked()
            {
                open = video.map(Path::to_owned);
            }
            if ui.button("Chọn video khác").clicked() {
                open = rfd::FileDialog::new()
                    .add_filter("Video", &["mp4", "mkv", "mov", "avi", "webm", "ts", "m2ts"])
                    .pick_file();
            }
        });
        if let Some(p) = open {
            let s = if video == Some(p.as_path()) {
                sub
            } else {
                None
            };
            self.mo(&p, s);
        }
        let mut reload = false;
        if let Some(p) = &self.player {
            let pos = p.number("time-pos").unwrap_or(0.0);
            let duration = p.number("duration").unwrap_or(0.0);
            let dung = p.flag("pause").unwrap_or(false);
            let toc = p.number("speed").unwrap_or(1.0);
            // thanh tua
            let mut keo = pos;
            if duration > 0.0 {
                ui.spacing_mut().slider_width = (ui.available_width() - 140.0).max(200.0);
                let r = ui.add(
                    egui::Slider::new(&mut keo, 0.0..=duration)
                        .show_value(false)
                        .trailing_fill(true),
                );
                if r.changed() {
                    lenh.push(l(&["seek", &format!("{keo:.2}"), "absolute+exact"]));
                }
            }
            ui.label(format!(
                "{} / {}   •   tốc độ {:.2}×{}",
                gio(pos),
                gio(duration),
                toc,
                if dung {
                    "   •   ĐANG TẠM DỪNG"
                } else {
                    ""
                }
            ));
            // hàng nút chính kiểu VLC
            ui.horizontal_wrapped(|ui| {
                for (nhan, goi_y, a) in [
                    (
                        "⏮ 1 phút",
                        "Lùi 1 phút (Ctrl+←)",
                        l(&["seek", "-60", "relative+exact"]),
                    ),
                    (
                        "⏪ 10 giây",
                        "Lùi 10 giây (←)",
                        l(&["seek", "-10", "relative+exact"]),
                    ),
                    (
                        "◀ 3 giây",
                        "Lùi 3 giây (Shift+←)",
                        l(&["seek", "-3", "relative+exact"]),
                    ),
                    (
                        if dung {
                            "▶ Phát"
                        } else {
                            "⏸ Tạm dừng"
                        },
                        "Phát / tạm dừng (phím cách)",
                        l(&["cycle", "pause"]),
                    ),
                    (
                        "3 giây ▶",
                        "Tới 3 giây (Shift+→)",
                        l(&["seek", "3", "relative+exact"]),
                    ),
                    (
                        "10 giây ⏩",
                        "Tới 10 giây (→)",
                        l(&["seek", "10", "relative+exact"]),
                    ),
                    (
                        "1 phút ⏭",
                        "Tới 1 phút (Ctrl+→)",
                        l(&["seek", "60", "relative+exact"]),
                    ),
                    ("⏹ Dừng", "Dừng, về đầu phim", l(&["seek", "0", "absolute"])),
                ] {
                    if ui.button(nhan).on_hover_text(goi_y).clicked() {
                        lenh.push(a);
                        if nhan == "⏹ Dừng" {
                            lenh.push(l(&["set", "pause", "yes"]));
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (nhan, goi_y, a) in [
                    ("◁ Khung trước", "Lùi 1 khung hình", l(&["frame-back-step"])),
                    ("Khung sau ▷", "Tới 1 khung hình (E)", l(&["frame-step"])),
                    (
                        "Chậm hơn",
                        "Giảm tốc độ phát ([)",
                        l(&["multiply", "speed", "0.9"]),
                    ),
                    ("Tốc độ thường", "Tốc độ 1× (=)", l(&["set", "speed", "1"])),
                    (
                        "Nhanh hơn",
                        "Tăng tốc độ phát (])",
                        l(&["multiply", "speed", "1.1"]),
                    ),
                ] {
                    if ui.button(nhan).on_hover_text(goi_y).clicked() {
                        lenh.push(a);
                    }
                }
                egui::ComboBox::from_id_salt("toc_do_phim")
                    .selected_text(format!("{toc:.2}×"))
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        for t in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
                            if ui
                                .selectable_label((toc - t).abs() < 0.01, format!("{t}×"))
                                .clicked()
                            {
                                lenh.push(l(&["set", "speed", &t.to_string()]));
                            }
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                for (nhan, goi_y, a) in [
                    (
                        "Toàn màn hình",
                        "F, thoát bằng Esc",
                        l(&["cycle", "fullscreen"]),
                    ),
                    (
                        "Luôn trên cùng",
                        "Cửa sổ phim nằm trên các cửa sổ khác",
                        l(&["cycle", "ontop"]),
                    ),
                    ("Tắt tiếng", "M", l(&["cycle", "mute"])),
                    (
                        "Chụp ảnh",
                        "Lưu ảnh khung hình cạnh file phim",
                        l(&["screenshot", "video"]),
                    ),
                    (
                        "Lặp A-B",
                        "Bấm lần 1 đặt A, lần 2 đặt B, lần 3 bỏ lặp (L)",
                        l(&["ab-loop"]),
                    ),
                    (
                        "Lặp cả phim",
                        "Bật / tắt phát lặp lại",
                        l(&["cycle-values", "loop-file", "inf", "no"]),
                    ),
                    (
                        "Tỉ lệ khung",
                        "Đổi tỉ lệ khung hình: 16:9, 4:3, 21:9, gốc",
                        l(&[
                            "cycle-values",
                            "video-aspect-override",
                            "16:9",
                            "4:3",
                            "2.35:1",
                            "-1",
                        ]),
                    ),
                    (
                        "Phóng to",
                        "Phóng to hình",
                        l(&["add", "video-zoom", "0.1"]),
                    ),
                    ("Thu nhỏ", "Thu nhỏ hình", l(&["add", "video-zoom", "-0.1"])),
                    (
                        "Xoay hình",
                        "Xoay 90°",
                        l(&["cycle-values", "video-rotate", "90", "180", "270", "0"]),
                    ),
                    (
                        "Hình gốc",
                        "Bỏ phóng to, xoay, tỉ lệ",
                        l(&["set", "video-zoom", "0"]),
                    ),
                ] {
                    if ui.button(nhan).on_hover_text(goi_y).clicked() {
                        lenh.push(a);
                        if nhan == "Hình gốc" {
                            lenh.push(l(&["set", "video-rotate", "0"]));
                            lenh.push(l(&["set", "video-aspect-override", "-1"]));
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (nhan, goi_y, a) in [
                    (
                        "Đổi tiếng",
                        "Đổi luồng âm thanh (B)",
                        l(&["cycle", "audio"]),
                    ),
                    ("Đổi phụ đề", "Đổi phụ đề đang hiện", l(&["cycle", "sub"])),
                    ("Ẩn / hiện phụ đề", "V", l(&["cycle", "sub-visibility"])),
                    (
                        "Chữ to hơn",
                        "Phóng to phụ đề",
                        l(&["add", "sub-scale", "0.1"]),
                    ),
                    (
                        "Chữ nhỏ hơn",
                        "Thu nhỏ phụ đề",
                        l(&["add", "sub-scale", "-0.1"]),
                    ),
                ] {
                    if ui.button(nhan).on_hover_text(goi_y).clicked() {
                        lenh.push(a);
                    }
                }
            });
            let mut vol = p.number("volume").unwrap_or(100.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = 220.0;
                if ui
                    .add(egui::Slider::new(&mut vol, 0.0..=200.0).text("Âm lượng %"))
                    .changed()
                {
                    lenh.push(l(&["set", "volume", &format!("{vol:.0}")]));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Lệch phụ đề:");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.delay)
                            .speed(50)
                            .suffix(" ms"),
                    )
                    .on_hover_text("Dương = phụ đề hiện muộn hơn, âm = sớm hơn")
                    .changed()
                {
                    lenh.push(l(&[
                        "set",
                        "sub-delay",
                        &(self.delay as f64 / 1000.0).to_string(),
                    ]));
                }
                ui.label("Lệch tiếng:");
                if ui
                    .add(
                        egui::DragValue::new(&mut self.audio_delay)
                            .speed(50)
                            .suffix(" ms"),
                    )
                    .on_hover_text(
                        "Dương = tiếng chậm lại, âm = tiếng sớm hơn (khớp lại tiếng với hình)",
                    )
                    .changed()
                {
                    lenh.push(l(&[
                        "set",
                        "audio-delay",
                        &(self.audio_delay as f64 / 1000.0).to_string(),
                    ]));
                }
                if ui.button("Đặt lệch về 0").clicked() {
                    self.delay = 0;
                    self.audio_delay = 0;
                    lenh.push(l(&["set", "sub-delay", "0"]));
                    lenh.push(l(&["set", "audio-delay", "0"]));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Nạp phụ đề").clicked() {
                    if let Some(s) = rfd::FileDialog::new()
                        .add_filter("Phụ đề", &["srt", "ass", "ssa", "vtt"])
                        .pick_file()
                    {
                        self.sub = Some(s);
                        reload = true;
                    }
                }
                if ui.button("Nạp lại phụ đề").clicked() {
                    lenh.push(l(&["sub-reload"]));
                }
            });
            ui.label(
                egui::RichText::new(
                    "Phím tắt: cách = phát/dừng • ←/→ = 10 giây (Shift 3 giây, Ctrl 1 phút) • ↑/↓ = âm lượng • \
                     [ ] = chậm/nhanh • = tốc độ thường • F toàn màn hình • M tắt tiếng • E khung sau • V phụ đề • B đổi tiếng • L lặp A-B. \
                     Trên cửa sổ phim: rê chuột xuống đáy để hiện thanh tua và nút, nhấp đúp = toàn màn hình.",
                )
                .small()
                .weak(),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        if let Some(p) = &self.player {
            for a in &lenh {
                let a: Vec<&str> = a.iter().map(String::as_str).collect();
                if let Err(e) = p.cmd(&a) {
                    self.error = e.to_string();
                }
            }
        }
        if reload {
            if let Err(e) = self.load_sub() {
                self.error = e.to_string();
            }
        }
        if ui.button("Đóng trình phát").clicked() {
            self.player = None;
            self.pending = false;
        }
        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    #[test]
    #[ignore = "requires bundled runtime and Windows desktop"]
    fn embedded_runtime_and_close() {
        let external = std::env::var_os("VIET_HOA_RUNTIME_TEST_ZIP")
            .map(std::fs::read)
            .transpose()
            .unwrap();
        let archive = external
            .as_deref()
            .unwrap_or(include_bytes!(concat!(env!("OUT_DIR"), "/mpv-runtime.zip")));
        assert!(!archive.is_empty(), "runtime missing");
        let root = std::env::temp_dir().join(format!("viethoa-smoke-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dll = extract_runtime(&root, archive).unwrap();
        {
            let api = Api::load_path(&dll).unwrap();
            let handle = unsafe { (api.create)() };
            assert!(!handle.is_null());
            let result = unsafe { (api.init)(handle) };
            unsafe { (api.end)(handle) };
            assert!(result >= 0);
        }
        let mut preview = Preview::default();
        let player = Player::new_with_api(Api::load_path(&dll).unwrap()).unwrap();
        let hwnd = player.window;
        preview.player = Some(player);
        unsafe { SendMessageW(hwnd, WM_CLOSE, Some(WPARAM(0)), Some(LPARAM(0))) };
        assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
        preview.poll_close(&egui::Context::default());
        assert!(preview.player.is_none());
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
        let _ = std::fs::remove_dir_all(&root);
    }
}
