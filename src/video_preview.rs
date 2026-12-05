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
    Foundation::{FreeLibrary, COLORREF, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
        CreateFontW, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse,
        EndPaint, FillRect, GetMonitorInfoW, GetStockObject, InvalidateRect, MonitorFromWindow,
        SelectObject, SetBkMode, SetTextColor, BLACK_BRUSH, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
        DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
        DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, HFONT, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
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
        AppendMenuW, BringWindowToTop, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyMenu, DestroyWindow, GetClientRect, GetWindowLongPtrW, GetWindowRect, IsWindow,
        IsWindowVisible, KillTimer, LoadCursorW, MoveWindow, RegisterClassW, SetForegroundWindow,
        SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TrackPopupMenu,
        CS_DBLCLKS, GWL_STYLE, HMENU, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW,
        MF_CHECKED, MF_SEPARATOR, MF_STRING, SET_WINDOW_POS_FLAGS, SWP_FRAMECHANGED, SWP_NOMOVE,
        SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_CLOSE,
        WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
        WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
        WS_CLIPSIBLINGS, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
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

    /// Thư viện video đã có chưa. Trang Video hỏi mỗi khung hình: trước đây mỗi lần hỏi là
    /// nạp rồi gỡ libmpv-2.dll (cùng hàng chục DLL phụ thuộc) → có lúc DLL tự abort khi gỡ,
    /// app văng ngay khi bấm vào Video. Nạp được một lần thì giữ DLL trong bộ nhớ, không gỡ nữa.
    fn co_san() -> bool {
        use std::sync::atomic::{AtomicBool, Ordering};
        static CO: AtomicBool = AtomicBool::new(false);
        if CO.load(Ordering::Relaxed) {
            return true;
        }
        match Self::load() {
            Ok(api) => {
                std::mem::forget(api); // giữ DLL nạp suốt đời app
                CO.store(true, Ordering::Relaxed);
                true
            }
            Err(_) => false,
        }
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
// ===== Cửa sổ phim + thanh điều khiển kiểu Media Player (Windows 11) vẽ ngay trong cửa sổ =====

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

/// Nút trên thanh điều khiển (giống Media Player của Windows 11).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nut {
    Tron,
    Truoc,
    Lui10,
    Phat,
    Toi30,
    Sau,
    Lap,
    PhuDe,
    AmLuong,
    ToanMan,
    ThuNho,
    Them,
}

const NHOM_GIUA: [Nut; 7] = [
    Nut::Tron,
    Nut::Truoc,
    Nut::Lui10,
    Nut::Phat,
    Nut::Toi30,
    Nut::Sau,
    Nut::Lap,
];
const NHOM_PHAI: [Nut; 5] = [
    Nut::PhuDe,
    Nut::AmLuong,
    Nut::ToanMan,
    Nut::ThuNho,
    Nut::Them,
];

/// Mã biểu tượng (Segoe Fluent Icons / MDL2 Assets).
pub fn ma_bieu_tuong(n: Nut, tt: &TrangThai) -> char {
    match n {
        Nut::Tron => '\u{E8B1}',
        Nut::Truoc => '\u{E892}',
        Nut::Lui10 => '\u{ED3C}',
        Nut::Phat if tt.pause => '\u{E768}',
        Nut::Phat => '\u{E769}',
        Nut::Toi30 => '\u{ED3D}',
        Nut::Sau => '\u{E893}',
        Nut::Lap if tt.lap == 2 => '\u{E8ED}',
        Nut::Lap => '\u{E8EE}',
        Nut::PhuDe => '\u{E7F0}',
        Nut::AmLuong if tt.mute => '\u{E74F}',
        Nut::AmLuong => '\u{E767}',
        Nut::ToanMan if tt.toan_man => '\u{E73F}',
        Nut::ToanMan => '\u{E740}',
        Nut::ThuNho if tt.thu_nho => '\u{E92D}',
        Nut::ThuNho => '\u{E92C}',
        Nut::Them => '\u{E712}',
    }
}

/// Chữ gợi ý khi rê chuột / đọc cho người dùng.
pub fn ten_nut(n: Nut) -> &'static str {
    match n {
        Nut::Tron => "Phát ngẫu nhiên",
        Nut::Truoc => "Bài trước",
        Nut::Lui10 => "Lùi 10 giây",
        Nut::Phat => "Phát / tạm dừng (phím cách)",
        Nut::Toi30 => "Tới 30 giây",
        Nut::Sau => "Bài sau",
        Nut::Lap => "Lặp lại: tắt → cả danh sách → một bài",
        Nut::PhuDe => "Phụ đề",
        Nut::AmLuong => "Âm lượng",
        Nut::ToanMan => "Toàn màn hình (F)",
        Nut::ThuNho => "Cửa sổ nhỏ nằm trên cùng",
        Nut::Them => "Thêm: tốc độ, đổi tiếng, chụp ảnh…",
    }
}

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

struct BoCuc {
    tua: Hcn,
    gio_trai: Hcn,
    gio_phai: Hcn,
    tieu_de: Hcn,
    nut: Vec<(Hcn, Nut)>,
    cao: i32,
}

/// Bố cục thanh điều khiển (toạ độ tính từ đỉnh thanh), giống Media Player: hàng trên là giờ + thanh
/// tua, hàng dưới: tên phim bên trái, nhóm nút giữa, nhóm nút phải. Cửa sổ hẹp thì nhóm phải xuống
/// hàng riêng và ẩn tên phim, nên lúc nào cũng thấy đủ nút.
fn bo_cuc(rong: i32, s: f32) -> BoCuc {
    let p = |v: f32| (v * s).round() as i32;
    let le = p(14.0);
    let o_gio = p(64.0);
    let gio_trai = Hcn {
        x: le,
        y: p(6.0),
        w: o_gio,
        h: p(22.0),
    };
    let gio_phai = Hcn {
        x: rong - le - o_gio,
        ..gio_trai
    };
    let tua = Hcn {
        x: le + o_gio + p(8.0),
        y: p(14.0),
        w: (rong - 2 * (le + o_gio + p(8.0))).max(p(40.0)),
        h: p(4.0),
    };
    // cửa sổ quá hẹp: thu nhỏ nút cho vừa (7 nút giữa = 6×40 + 52 + 6×6 = 328 điểm)
    let k = ((rong - 2 * le) as f32 / (328.0 * s)).min(1.0);
    let q = |v: f32| (v * s * k).floor() as i32;
    let (nho, to) = (q(40.0), q(52.0));
    let cach = q(6.0);
    let rong_giua: i32 = NHOM_GIUA
        .iter()
        .map(|n| if *n == Nut::Phat { to } else { nho } + cach)
        .sum::<i32>()
        - cach;
    let rong_phai = NHOM_PHAI.len() as i32 * (nho + cach) - cach;
    let y1 = p(34.0);
    let mut nut = Vec::new();
    let mut x = (rong - rong_giua) / 2;
    for n in NHOM_GIUA {
        let c = if n == Nut::Phat { to } else { nho };
        nut.push((
            Hcn {
                x,
                y: y1 + (to - c) / 2,
                w: c,
                h: c,
            },
            n,
        ));
        x += c + cach;
    }
    let mot_hang = (rong - rong_giua) / 2 >= rong_phai + le + cach;
    let (xp, yp) = if mot_hang {
        (rong - le - rong_phai, y1 + (to - nho) / 2)
    } else {
        ((rong - rong_phai) / 2, y1 + to + cach)
    };
    for (i, n) in NHOM_PHAI.into_iter().enumerate() {
        nut.push((
            Hcn {
                x: xp + i as i32 * (nho + cach),
                y: yp,
                w: nho,
                h: nho,
            },
            n,
        ));
    }
    let tieu_de_w = (rong - rong_giua) / 2 - le - p(16.0);
    let tieu_de = Hcn {
        x: le,
        y: y1,
        w: if mot_hang && tieu_de_w > p(80.0) {
            tieu_de_w
        } else {
            0
        },
        h: to,
    };
    let cao = if mot_hang {
        y1 + to + p(10.0)
    } else {
        yp + nho + p(10.0)
    };
    BoCuc {
        tua,
        gio_trai,
        gio_phai,
        tieu_de,
        nut,
        cao,
    }
}

/// Trạng thái phim đang phát (đọc mỗi 250 ms).
#[derive(Clone, Copy, Default, Debug)]
pub struct TrangThai {
    pub pos: f64,
    pub dur: f64,
    pub pause: bool,
    pub vol: f64,
    pub mute: bool,
    pub speed: f64,
    pub sub: bool,
    pub eof: bool,
    pub toan_man: bool,
    pub thu_nho: bool,
    pub tron: bool,
    /// 0 = không lặp, 1 = lặp cả danh sách, 2 = lặp một bài
    pub lap: u8,
}

/// Việc cửa sổ phim nhờ `Preview` làm (cần hàng chờ / hộp chọn file).
#[derive(Clone, Copy, PartialEq, Debug)]
enum YeuCau {
    Truoc,
    Sau,
    HetPhim,
    NapPhuDe,
}

struct Phien {
    video: isize,
    core: Rc<Core>,
    tt: TrangThai,
    tieu_de: String,
    mpv_toan_man: bool,
    kieu_cu: isize,
    khung_cu: RECT,
    khung_truoc_nho: RECT,
    dang_keo: bool,
    het_da_bao: bool,
    yeu_cau: Vec<YeuCau>,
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

/// (rộng, cao vùng khách, cao thanh điều khiển)
fn cao_thanh(h: HWND) -> (i32, i32, i32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    let (w, ht) = (rc.right - rc.left, rc.bottom - rc.top);
    (w, ht, bo_cuc(w, ti_le(h)).cao.min(ht))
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

fn khung_man_hinh(h: HWND) -> RECT {
    let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    mi.rcMonitor
}

fn dat_vi_tri(h: HWND, r: RECT, sau: Option<HWND>, them: SET_WINDOW_POS_FLAGS) {
    unsafe {
        let _ = SetWindowPos(
            h,
            sau,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_FRAMECHANGED | SWP_SHOWWINDOW | them,
        );
    }
}

fn dat_toan_man(h: HWND, bat: bool) {
    let Some((dang, kieu_cu, khung_cu)) = voi_phien(|p| (p.tt.toan_man, p.kieu_cu, p.khung_cu))
    else {
        return;
    };
    if dang == bat {
        return;
    }
    if bat {
        let kieu = unsafe { GetWindowLongPtrW(h, GWL_STYLE) };
        let mut khung = RECT::default();
        unsafe {
            let _ = GetWindowRect(h, &mut khung);
        }
        voi_phien(|p| {
            p.tt.toan_man = true;
            p.kieu_cu = kieu;
            p.khung_cu = khung;
        });
        unsafe {
            SetWindowLongPtrW(
                h,
                GWL_STYLE,
                (WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN).0 as isize,
            );
        }
        dat_vi_tri(h, khung_man_hinh(h), Some(HWND_TOP), SWP_NOOWNERZORDER);
    } else {
        voi_phien(|p| p.tt.toan_man = false);
        unsafe {
            SetWindowLongPtrW(h, GWL_STYLE, kieu_cu);
        }
        dat_vi_tri(h, khung_cu, None, SWP_NOZORDER);
    }
    xep(h);
}

/// Cửa sổ nhỏ nằm trên cùng (như nút "mini player" của Media Player).
fn dat_thu_nho(h: HWND, bat: bool, core: &Core) {
    if voi_phien(|p| p.tt.toan_man).unwrap_or(false) {
        dat_toan_man(h, false);
        let _ = core.cmd(&["set", "fullscreen", "no"]);
        voi_phien(|p| p.mpv_toan_man = false);
    }
    if bat {
        let mut cu = RECT::default();
        unsafe {
            let _ = GetWindowRect(h, &mut cu);
        }
        let m = khung_man_hinh(h);
        let s = ti_le(h);
        let w = (560.0 * s) as i32;
        let ht = (315.0 * s) as i32 + bo_cuc(w, s).cao + (40.0 * s) as i32;
        voi_phien(|p| {
            p.tt.thu_nho = true;
            p.khung_truoc_nho = cu;
        });
        let r = RECT {
            left: m.right - w - (24.0 * s) as i32,
            top: m.bottom - ht - (64.0 * s) as i32,
            right: m.right - (24.0 * s) as i32,
            bottom: m.bottom - (64.0 * s) as i32,
        };
        dat_vi_tri(h, r, Some(HWND_TOPMOST), SWP_NOOWNERZORDER);
    } else {
        let cu = voi_phien(|p| {
            p.tt.thu_nho = false;
            p.khung_truoc_nho
        })
        .unwrap_or_default();
        dat_vi_tri(h, cu, Some(HWND_NOTOPMOST), SWP_NOOWNERZORDER);
    }
    xep(h);
}

fn l(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn chay(core: &Core, ds: &[Vec<String>]) {
    for a in ds {
        let a: Vec<&str> = a.iter().map(String::as_str).collect();
        let _ = core.cmd(&a);
    }
}

// ---- menu bật lên (phụ đề / âm lượng / thêm) ----
const M_AN_PHU_DE: usize = 1;
const M_DOI_PHU_DE: usize = 2;
const M_NAP_PHU_DE: usize = 3;
const M_PD_SOM: usize = 4;
const M_PD_MUON: usize = 5;
const M_PD_TO: usize = 6;
const M_PD_NHO: usize = 7;
const M_TAT_TIENG: usize = 10;
const M_AM_LUONG: usize = 11; // 11..=18
const M_TOC_DO: usize = 30; // 30..=37
const M_DOI_TIENG: usize = 40;
const M_TIENG_SOM: usize = 41;
const M_TIENG_MUON: usize = 42;
const M_CHUP: usize = 43;
const M_AB: usize = 44;
const M_TI_LE: usize = 50; // 50..=53
const M_XOAY: usize = 55;
const M_KHUNG_SAU: usize = 56;
const M_KHUNG_TRUOC: usize = 57;
const M_TREN_CUNG: usize = 58;

const MUC_AM_LUONG: [u32; 8] = [10, 25, 50, 75, 100, 125, 150, 200];
const MUC_TOC_DO: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const MUC_TI_LE: [(&str, &str); 4] = [
    ("Gốc", "-1"),
    ("16:9", "16:9"),
    ("4:3", "4:3"),
    ("21:9", "2.35:1"),
];

fn chu_w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn them_muc(m: HMENU, id: usize, chu: &str, chon: bool) {
    let w = chu_w(chu);
    let co = if chon {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING
    };
    unsafe {
        let _ = AppendMenuW(m, co, id, PCWSTR(w.as_ptr()));
    }
}

unsafe fn them_ngan(m: HMENU) {
    unsafe {
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
    }
}

/// Hiện menu ngay trên nút `r` (toạ độ trong cửa sổ), trả mã mục được chọn (0 = bỏ).
fn hien_menu(h: HWND, r: &Hcn, dung_menu: impl FnOnce(HMENU)) -> usize {
    let Ok(m) = (unsafe { CreatePopupMenu() }) else {
        return 0;
    };
    dung_menu(m);
    let (_, ht, cao) = cao_thanh(h);
    let mut pt = POINT {
        x: r.x,
        y: ht - cao + r.y,
    };
    unsafe {
        let _ = ClientToScreen(h, &mut pt);
        let id = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
            pt.x,
            pt.y,
            Some(0),
            h,
            None,
        );
        let _ = DestroyMenu(m);
        id.0 as usize
    }
}

fn menu_phu_de(h: HWND, r: &Hcn, core: &Core, tt: &TrangThai) {
    let id = hien_menu(h, r, |m| unsafe {
        them_muc(m, M_AN_PHU_DE, "Hiện phụ đề", tt.sub);
        them_muc(m, M_DOI_PHU_DE, "Đổi phụ đề (trong file phim)", false);
        them_muc(m, M_NAP_PHU_DE, "Chọn file phụ đề…", false);
        them_ngan(m);
        them_muc(m, M_PD_SOM, "Phụ đề sớm hơn 0,1 giây", false);
        them_muc(m, M_PD_MUON, "Phụ đề muộn hơn 0,1 giây", false);
        them_muc(m, M_PD_TO, "Chữ phụ đề to hơn", false);
        them_muc(m, M_PD_NHO, "Chữ phụ đề nhỏ hơn", false);
    });
    let ds = match id {
        M_AN_PHU_DE => vec![l(&["cycle", "sub-visibility"])],
        M_DOI_PHU_DE => vec![l(&["cycle", "sub"])],
        M_PD_SOM => vec![l(&["add", "sub-delay", "-0.1"])],
        M_PD_MUON => vec![l(&["add", "sub-delay", "0.1"])],
        M_PD_TO => vec![l(&["add", "sub-scale", "0.1"])],
        M_PD_NHO => vec![l(&["add", "sub-scale", "-0.1"])],
        M_NAP_PHU_DE => {
            voi_phien(|p| p.yeu_cau.push(YeuCau::NapPhuDe));
            Vec::new()
        }
        _ => Vec::new(),
    };
    chay(core, &ds);
}

fn menu_am_luong(h: HWND, r: &Hcn, core: &Core, tt: &TrangThai) {
    let id = hien_menu(h, r, |m| unsafe {
        them_muc(m, M_TAT_TIENG, "Tắt tiếng (M)", tt.mute);
        them_ngan(m);
        for (i, v) in MUC_AM_LUONG.iter().enumerate() {
            let chon = (tt.vol - *v as f64).abs() < 2.5;
            them_muc(m, M_AM_LUONG + i, &format!("Âm lượng {v}%"), chon);
        }
    });
    if id == M_TAT_TIENG {
        let _ = core.cmd(&["cycle", "mute"]);
    } else if (M_AM_LUONG..M_AM_LUONG + MUC_AM_LUONG.len()).contains(&id) {
        let v = MUC_AM_LUONG[id - M_AM_LUONG];
        chay(
            core,
            &[
                l(&["set", "volume", &v.to_string()]),
                l(&["set", "mute", "no"]),
            ],
        );
    }
}

fn menu_them(h: HWND, r: &Hcn, core: &Core, tt: &TrangThai) {
    let tren_cung = core.flag("ontop").unwrap_or(false);
    let id = hien_menu(h, r, |m| unsafe {
        for (i, t) in MUC_TOC_DO.iter().enumerate() {
            them_muc(
                m,
                M_TOC_DO + i,
                &format!("Tốc độ {t}×"),
                (tt.speed - t).abs() < 0.01,
            );
        }
        them_ngan(m);
        them_muc(m, M_DOI_TIENG, "Đổi luồng âm thanh (B)", false);
        them_muc(m, M_TIENG_SOM, "Tiếng sớm hơn 0,1 giây", false);
        them_muc(m, M_TIENG_MUON, "Tiếng muộn hơn 0,1 giây", false);
        them_ngan(m);
        them_muc(m, M_CHUP, "Chụp ảnh khung hình (S)", false);
        them_muc(m, M_AB, "Lặp đoạn A-B (L)", false);
        them_muc(m, M_KHUNG_TRUOC, "Lùi 1 khung hình", false);
        them_muc(m, M_KHUNG_SAU, "Tới 1 khung hình (E)", false);
        them_ngan(m);
        for (i, (t, _)) in MUC_TI_LE.iter().enumerate() {
            them_muc(m, M_TI_LE + i, &format!("Tỉ lệ khung hình: {t}"), false);
        }
        them_muc(m, M_XOAY, "Xoay hình 90°", false);
        them_muc(m, M_TREN_CUNG, "Luôn nằm trên cùng", tren_cung);
    });
    let ds = match id {
        i if (M_TOC_DO..M_TOC_DO + MUC_TOC_DO.len()).contains(&i) => {
            vec![l(&["set", "speed", &MUC_TOC_DO[i - M_TOC_DO].to_string()])]
        }
        i if (M_TI_LE..M_TI_LE + MUC_TI_LE.len()).contains(&i) => {
            vec![l(&[
                "set",
                "video-aspect-override",
                MUC_TI_LE[i - M_TI_LE].1,
            ])]
        }
        M_DOI_TIENG => vec![l(&["cycle", "audio"])],
        M_TIENG_SOM => vec![l(&["add", "audio-delay", "-0.1"])],
        M_TIENG_MUON => vec![l(&["add", "audio-delay", "0.1"])],
        M_CHUP => vec![l(&["screenshot", "video"])],
        M_AB => vec![l(&["ab-loop"])],
        M_KHUNG_SAU => vec![l(&["frame-step"])],
        M_KHUNG_TRUOC => vec![l(&["frame-back-step"])],
        M_XOAY => vec![l(&[
            "cycle-values",
            "video-rotate",
            "90",
            "180",
            "270",
            "0",
        ])],
        M_TREN_CUNG => {
            unsafe {
                let _ = SetWindowPos(
                    h,
                    Some(if tren_cung {
                        HWND_NOTOPMOST
                    } else {
                        HWND_TOPMOST
                    }),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
            }
            vec![l(&["set", "ontop", if tren_cung { "no" } else { "yes" }])]
        }
        _ => Vec::new(),
    };
    chay(core, &ds);
}

fn bam_nut(h: HWND, n: Nut, r: Option<Hcn>) {
    let Some((core, tt)) = voi_phien(|p| (p.core.clone(), p.tt)) else {
        return;
    };
    let r = r.unwrap_or_default();
    match n {
        Nut::Phat => chay(&core, &[l(&["cycle", "pause"])]),
        Nut::Lui10 => chay(&core, &[l(&["seek", "-10", "relative+exact"])]),
        Nut::Toi30 => chay(&core, &[l(&["seek", "30", "relative+exact"])]),
        Nut::Truoc => {
            if tt.pos > 3.0 {
                chay(&core, &[l(&["seek", "0", "absolute"])]);
            } else {
                voi_phien(|p| p.yeu_cau.push(YeuCau::Truoc));
            }
        }
        Nut::Sau => {
            voi_phien(|p| p.yeu_cau.push(YeuCau::Sau));
        }
        Nut::Tron => {
            voi_phien(|p| p.tt.tron = !p.tt.tron);
        }
        Nut::Lap => {
            let moi = (tt.lap + 1) % 3;
            voi_phien(|p| p.tt.lap = moi);
            let _ = core.cmd(&["set", "loop-file", if moi == 2 { "inf" } else { "no" }]);
        }
        Nut::PhuDe => menu_phu_de(h, &r, &core, &tt),
        Nut::AmLuong => menu_am_luong(h, &r, &core, &tt),
        Nut::Them => menu_them(h, &r, &core, &tt),
        Nut::ToanMan => {
            let fs = tt.toan_man;
            if tt.thu_nho {
                dat_thu_nho(h, false, &core);
            }
            let _ = core.cmd(&["set", "fullscreen", if fs { "no" } else { "yes" }]);
            voi_phien(|p| p.mpv_toan_man = !fs);
            dat_toan_man(h, !fs);
        }
        Nut::ThuNho => dat_thu_nho(h, !tt.thu_nho, &core),
    }
    cap_nhat(h);
}

/// Đọc trạng thái phim, đồng bộ toàn màn hình (nhấp đúp / Esc trên hình), báo hết phim, vẽ lại thanh.
fn cap_nhat(h: HWND) {
    let Some(core) = voi_phien(|p| p.core.clone()) else {
        return;
    };
    let pos = core.number("time-pos").unwrap_or(0.0);
    let dur = core.number("duration").unwrap_or(0.0);
    let pause = core.flag("pause").unwrap_or(false);
    let vol = core.number("volume").unwrap_or(100.0);
    let mute = core.flag("mute").unwrap_or(false);
    let speed = core.number("speed").unwrap_or(1.0);
    let sub = core.flag("sub-visibility").unwrap_or(true);
    let eof = core.flag("eof-reached").unwrap_or(false);
    let mpv_fs = core.flag("fullscreen").unwrap_or(false);
    let doi_fs = voi_phien(|p| {
        p.tt = TrangThai {
            pos,
            dur,
            pause,
            vol,
            mute,
            speed,
            sub,
            eof,
            ..p.tt
        };
        if eof && !p.het_da_bao && p.tt.lap != 2 {
            p.het_da_bao = true;
            p.yeu_cau.push(YeuCau::HetPhim);
        } else if !eof {
            p.het_da_bao = false;
        }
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
    let tua = bo_cuc(w, ti_le(h)).tua;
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

fn ve_chu(hdc: HDC, chu: &str, r: &Hcn, canh: DRAW_TEXT_FORMAT) {
    let mut w: Vec<u16> = chu.encode_utf16().collect();
    let mut rc = r.rect();
    unsafe {
        DrawTextW(
            hdc,
            &mut w,
            &mut rc,
            canh | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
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

fn tron(hdc: HDC, r: &Hcn, nen: COLORREF, vien: COLORREF, day: i32) {
    unsafe {
        let b = CreateSolidBrush(nen);
        let p = CreatePen(PS_SOLID, day, vien);
        let b_cu = SelectObject(hdc, b.into());
        let p_cu = SelectObject(hdc, p.into());
        let _ = Ellipse(hdc, r.x, r.y, r.x + r.w, r.y + r.h);
        SelectObject(hdc, b_cu);
        SelectObject(hdc, p_cu);
        let _ = DeleteObject(b.into());
        let _ = DeleteObject(p.into());
    }
}

fn tao_font(co: f32, dam: i32, ten: PCWSTR) -> HFONT {
    unsafe {
        CreateFontW(
            -(co as i32),
            0,
            0,
            0,
            dam,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            ten,
        )
    }
}

/// Font biểu tượng: Segoe Fluent Icons (Windows 11), không có thì Segoe MDL2 Assets (Windows 10).
fn ten_font_bieu_tuong() -> PCWSTR {
    let w11 = crate::kieu::file_font_bieu_tuong()
        .and_then(|p| {
            p.file_name()
                .map(|f| f.eq_ignore_ascii_case("SegoeIcons.ttf"))
        })
        .unwrap_or(false);
    if w11 {
        w!("Segoe Fluent Icons")
    } else {
        w!("Segoe MDL2 Assets")
    }
}

const MAU_NEN: COLORREF = COLORREF(0x00201C1C);
const MAU_CHU: COLORREF = COLORREF(0x00F2F2F2);
const MAU_MO: COLORREF = COLORREF(0x00A8A8A8);
const MAU_NHAN: COLORREF = COLORREF(0x00007AFF); // cam (BGR)

fn ve_thanh(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = unsafe { BeginPaint(h, &mut ps) };
    let (w, ht, cao) = cao_thanh(h);
    let s = ti_le(h);
    let (tt, tieu_de) = voi_phien(|p| (p.tt, p.tieu_de.clone())).unwrap_or_default();
    let bc = bo_cuc(w, s);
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
            MAU_NEN,
        );
        // thanh tua mảnh + chấm tròn cam
        to(mem, &bc.tua, COLORREF(0x00686060));
        if tt.dur > 0.0 {
            let da = ((tt.pos / tt.dur).clamp(0.0, 1.0) * bc.tua.w as f64) as i32;
            to(mem, &Hcn { w: da, ..bc.tua }, MAU_NHAN);
            let d = (14.0 * s) as i32;
            tron(
                mem,
                &Hcn {
                    x: bc.tua.x + da - d / 2,
                    y: bc.tua.y + bc.tua.h / 2 - d / 2,
                    w: d,
                    h: d,
                },
                MAU_NHAN,
                COLORREF(0x00303030),
                (2.0 * s) as i32,
            );
        }
        SetBkMode(mem, TRANSPARENT);
        let font = tao_font(14.0 * s, 400, w!("Segoe UI"));
        let font_cu = SelectObject(mem, font.into());
        SetTextColor(mem, MAU_CHU);
        ve_chu(mem, &gio(tt.pos), &bc.gio_trai, DT_LEFT);
        ve_chu(mem, &gio(tt.dur), &bc.gio_phai, DT_RIGHT);
        if bc.tieu_de.w > 0 {
            let font_to = tao_font(17.0 * s, 600, w!("Segoe UI"));
            SelectObject(mem, font_to.into());
            ve_chu(mem, &tieu_de, &bc.tieu_de, DT_LEFT);
            SelectObject(mem, font.into());
            let _ = DeleteObject(font_to.into());
        }
        // cỡ biểu tượng theo cỡ nút (nút nhỏ lại khi cửa sổ hẹp)
        let cn = bc.nut.first().map_or(40.0 * s, |(r, _)| r.w as f32);
        let bt = tao_font(cn * 0.45, 400, ten_font_bieu_tuong());
        let bt_to = tao_font(cn * 0.55, 400, ten_font_bieu_tuong());
        for (r, n) in &bc.nut {
            let ma = ma_bieu_tuong(*n, &tt);
            let bat = match n {
                Nut::Tron => tt.tron,
                Nut::Lap => tt.lap > 0,
                _ => false,
            };
            if *n == Nut::Phat {
                // nút phát tròn lớn có viền cam như Media Player
                tron(mem, r, COLORREF(0x00302B2B), MAU_NHAN, (3.0 * s) as i32);
                SelectObject(mem, bt_to.into());
            } else {
                SelectObject(mem, bt.into());
            }
            SetTextColor(mem, if bat { MAU_NHAN } else { MAU_CHU });
            ve_chu(mem, &ma.to_string(), r, DT_CENTER);
        }
        SetTextColor(mem, MAU_MO);
        let _ = BitBlt(hdc, 0, ht - cao, w, cao, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, font_cu);
        SelectObject(mem, cu);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bt.into());
        let _ = DeleteObject(bt_to.into());
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(h, &ps);
    }
}

/// Giây → "1:02:03" / "0:02:03" kiểu Media Player.
fn gio(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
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

fn nut_tai(hwnd: HWND, lp: LPARAM) -> (i32, i32, BoCuc) {
    let (x, y) = xy(lp);
    let (w, ht, cao) = cao_thanh(hwnd);
    (x, y - (ht - cao), bo_cuc(w, ti_le(hwnd)))
}

// Giữ cửa sổ sống tới khi libmpv nhả cửa sổ vẽ con: đóng = ẩn, Preview tự dọn.
unsafe extern "system" fn video_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            dat_toan_man(hwnd, false);
            if let Some(core) = voi_phien(|p| p.core.clone()) {
                let _ = core.cmd(&["set", "pause", "yes"]);
            }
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
            let (x, y, bc) = nut_tai(hwnd, lp);
            unsafe {
                let _ = SetFocus(Some(hwnd));
            }
            let vung_tua = Hcn {
                y: bc.tua.y - (10.0 * ti_le(hwnd)) as i32,
                h: bc.tua.h + (20.0 * ti_le(hwnd)) as i32,
                ..bc.tua
            };
            if vung_tua.chua(x, y) {
                voi_phien(|p| p.dang_keo = true);
                unsafe {
                    SetCapture(hwnd);
                }
                tua_theo_chuot(hwnd, x, false);
            } else if let Some((r, n)) = bc.nut.iter().find(|(r, _)| r.chua(x, y)) {
                bam_nut(hwnd, *n, Some(*r));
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
            if let Some(core) = voi_phien(|p| p.core.clone()) {
                chay(
                    &core,
                    &[
                        l(&["add", "volume", if len { "5" } else { "-5" }]),
                        l(&["set", "mute", "no"]),
                    ],
                );
            }
            cap_nhat(hwnd);
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let phim = (wp.0 & 0xFFFF) as u16;
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let core = voi_phien(|p| p.core.clone());
            let lenh: Option<Vec<String>> = match VIRTUAL_KEY(phim) {
                VK_LEFT if ctrl => Some(l(&["seek", "-60", "relative+exact"])),
                VK_LEFT if shift => Some(l(&["seek", "-3", "relative+exact"])),
                VK_LEFT => Some(l(&["seek", "-10", "relative+exact"])),
                VK_RIGHT if ctrl => Some(l(&["seek", "60", "relative+exact"])),
                VK_RIGHT if shift => Some(l(&["seek", "3", "relative+exact"])),
                VK_RIGHT => Some(l(&["seek", "10", "relative+exact"])),
                VK_UP => Some(l(&["add", "volume", "5"])),
                VK_DOWN => Some(l(&["add", "volume", "-5"])),
                k if k.0 == u16::from(b'M') => Some(l(&["cycle", "mute"])),
                k if k.0 == u16::from(b'V') => Some(l(&["cycle", "sub-visibility"])),
                k if k.0 == u16::from(b'B') => Some(l(&["cycle", "audio"])),
                k if k.0 == u16::from(b'S') => Some(l(&["screenshot", "video"])),
                k if k.0 == u16::from(b'L') => Some(l(&["ab-loop"])),
                k if k.0 == u16::from(b'E') => Some(l(&["frame-step"])),
                k if k.0 == 0xDB => Some(l(&["multiply", "speed", "0.9"])),
                k if k.0 == 0xDD => Some(l(&["multiply", "speed", "1.1"])),
                k if k.0 == 0xBB => Some(l(&["set", "speed", "1"])),
                _ => None,
            };
            if let (Some(c), Some(a)) = (&core, lenh) {
                chay(c, &[a]);
                cap_nhat(hwnd);
                return LRESULT(0);
            }
            let nut = match VIRTUAL_KEY(phim) {
                VK_SPACE => Some(Nut::Phat),
                VK_ESCAPE if voi_phien(|p| p.tt.toan_man).unwrap_or(false) => Some(Nut::ToanMan),
                k if k.0 == u16::from(b'F') => Some(Nut::ToanMan),
                k if k.0 == u16::from(b'N') => Some(Nut::Sau),
                k if k.0 == u16::from(b'P') => Some(Nut::Truoc),
                _ => None,
            };
            if let Some(n) = nut {
                bam_nut(hwnd, n, None);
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
                    pause: true,
                    ..Default::default()
                },
                tieu_de: String::new(),
                mpv_toan_man: false,
                kieu_cu: 0,
                khung_cu: RECT::default(),
                khung_truoc_nho: RECT::default(),
                dang_keo: false,
                het_da_bao: false,
                yeu_cau: Vec::new(),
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
            ("hwdec", "auto-safe".into()),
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
    fn dang_hien(&self) -> bool {
        unsafe { IsWindow(Some(self.window)).as_bool() && IsWindowVisible(self.window).as_bool() }
    }
}

#[cfg(test)]
mod bo_cuc_tests {
    use super::*;

    #[test]
    fn nut_khong_tran_va_khong_chong() {
        for rong in [420, 640, 960, 1280, 1920, 3440] {
            for s in [1.0f32, 1.5] {
                let bc = bo_cuc(rong, s);
                assert_eq!(bc.nut.len(), NHOM_GIUA.len() + NHOM_PHAI.len());
                assert!(bc.tua.w > 0);
                for (i, (a, _)) in bc.nut.iter().enumerate() {
                    assert!(a.x >= 0 && a.x + a.w <= rong, "{rong} {s} {a:?}");
                    assert!(a.y + a.h <= bc.cao);
                    for (b, _) in &bc.nut[i + 1..] {
                        let chong = a.x < b.x + b.w
                            && b.x < a.x + a.w
                            && a.y < b.y + b.h
                            && b.y < a.y + a.h;
                        assert!(!chong, "{rong} {s} {a:?} {b:?}");
                    }
                }
            }
        }
        // rộng: một hàng nút + tên phim; hẹp: nhóm phải xuống hàng
        assert!(bo_cuc(1920, 1.0).cao < bo_cuc(420, 1.0).cao);
        assert!(bo_cuc(1920, 1.0).tieu_de.w > 0);
        assert_eq!(gio(3725.0), "1:02:05");
    }
}

// ===== Preview: mở phim, hàng chờ phát, nạp phụ đề =====

/// Một mục trong hàng chờ: phim + phụ đề đi kèm (nếu có).
#[derive(Clone, Debug, PartialEq)]
pub struct Muc {
    pub phim: PathBuf,
    pub phu_de: Option<PathBuf>,
}

/// Phụ đề cùng tên đặt cạnh phim (ưu tiên bản tiếng Việt).
pub fn tim_phu_de(p: &Path) -> Option<PathBuf> {
    let ten = p.file_stem()?.to_string_lossy().into_owned();
    let dir = p.parent()?;
    [
        format!("{ten}.vi.srt"),
        format!("{ten}.srt"),
        format!("{ten}.ass"),
        format!("{ten}.vtt"),
    ]
    .iter()
    .map(|f| dir.join(f))
    .find(|f| f.is_file())
}

pub struct Preview {
    player: Option<Player>,
    sub: Option<PathBuf>,
    error: String,
    pending: bool,
    runtime_job: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    /// phụ đề đã nạp vào trình xem
    sub_da_nap: bool,
    /// phim chờ mở khi thư viện video cài xong
    mo_sau: Option<usize>,
    /// hàng chờ phát và bài đang phát
    pub hang_cho: Vec<Muc>,
    pub vi_tri: usize,
    /// trạng thái tròn / lặp giữ lại khi mở cửa sổ phim mới
    tron: bool,
    lap: u8,
    hat_giong: u64,
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            player: None,
            sub: None,
            error: String::new(),
            pending: false,
            runtime_job: None,
            sub_da_nap: false,
            mo_sau: None,
            hang_cho: Vec::new(),
            vi_tri: 0,
            tron: false,
            lap: 0,
            hat_giong: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1),
        }
    }
}

impl Preview {
    /// Ghi phụ đề .ass (font to, viền rõ) và trả đường dẫn; file khác .srt dùng nguyên.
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
        let text = String::from_utf8_lossy(&data);
        anyhow::ensure!(!text.trim().is_empty(), "Phụ đề trống");
        let dir = crate::duong_dan::du_lieu().join("tam");
        std::fs::create_dir_all(&dir)?;
        let out = dir.join("phu_de_xem.ass");
        std::fs::write(&out, crate::phu_de_phim::srt_sang_ass(&text, None))?;
        Ok(out)
    }

    /// Mở một phim (kèm phụ đề) bằng trình xem của app.
    pub fn mo(&mut self, p: &Path, s: Option<&Path>) {
        self.hang_cho = vec![Muc {
            phim: p.to_owned(),
            phu_de: s.map(Path::to_owned).or_else(|| tim_phu_de(p)),
        }];
        self.phat(0);
    }

    /// Phát cả danh sách, bắt đầu từ mục `i` (phụ đề cùng tên tự nạp).
    pub fn phat_ds(&mut self, ds: &[PathBuf], i: usize) {
        if ds.is_empty() {
            return;
        }
        self.hang_cho = ds
            .iter()
            .map(|p| Muc {
                phim: p.clone(),
                phu_de: tim_phu_de(p),
            })
            .collect();
        self.phat(i.min(ds.len() - 1));
    }

    /// Thêm vào cuối hàng chờ (chưa phát gì thì phát luôn).
    pub fn them_hang_cho(&mut self, ds: &[PathBuf]) {
        let trong = self.hang_cho.is_empty() || self.player.is_none();
        let dau = self.hang_cho.len();
        self.hang_cho.extend(ds.iter().map(|p| Muc {
            phim: p.clone(),
            phu_de: tim_phu_de(p),
        }));
        if trong && !ds.is_empty() {
            self.phat(dau);
        }
    }

    pub fn xoa_hang_cho(&mut self, i: usize) {
        if i < self.hang_cho.len() {
            self.hang_cho.remove(i);
            if i < self.vi_tri {
                self.vi_tri -= 1;
            }
        }
    }

    /// Phim đang phát (hoặc vừa phát).
    pub fn dang_phat(&self) -> Option<&Muc> {
        self.hang_cho.get(self.vi_tri)
    }

    pub fn dang_mo(&self) -> bool {
        self.player.as_ref().is_some_and(Player::dang_hien)
    }

    /// Trạng thái để vẽ thanh phát nhỏ trong app.
    pub fn trang_thai(&self) -> Option<TrangThai> {
        self.player.as_ref()?;
        voi_phien(|p| p.tt)
    }

    /// Bấm nút từ thanh phát nhỏ trong app (cùng tác dụng nút trên cửa sổ phim).
    pub fn bam(&mut self, n: Nut) {
        match (&self.player, n) {
            (Some(p), _) if p.dang_hien() => {
                if matches!(n, Nut::PhuDe | Nut::AmLuong | Nut::Them) {
                    let _ = unsafe { SetForegroundWindow(p.window) };
                } else {
                    bam_nut(p.window, n, None);
                }
            }
            (_, Nut::Phat) if !self.hang_cho.is_empty() => self.phat(self.vi_tri),
            _ => {}
        }
    }

    /// Tua tới giây `giay` (từ thanh phát nhỏ / danh sách lời thoại).
    pub fn tua(&mut self, giay: f64) {
        if let Some(p) = &self.player {
            let _ = p.cmd(&["seek", &format!("{giay:.2}"), "absolute+exact"]);
        }
    }

    pub fn am_luong(&mut self, v: f64) {
        if let Some(p) = &self.player {
            let _ = p.cmd(&["set", "volume", &format!("{v:.0}")]);
            let _ = p.cmd(&["set", "mute", "no"]);
        }
    }

    /// Đưa cửa sổ phim lên trước.
    pub fn hien_cua_so(&mut self) {
        if let Some(p) = &self.player {
            unsafe {
                let _ = ShowWindow(p.window, SW_SHOW);
                let _ = BringWindowToTop(p.window);
                let _ = SetForegroundWindow(p.window);
            }
        }
    }

    fn phat(&mut self, i: usize) {
        self.error.clear();
        let Some(m) = self.hang_cho.get(i).cloned() else {
            return;
        };
        self.vi_tri = i;
        if !m.phim.is_file() {
            self.error = format!("Không tìm thấy file: {}", m.phim.display());
            return;
        }
        // dùng lại cửa sổ đang mở, không thì mở cửa sổ mới
        if !self.dang_mo() {
            self.player = None;
            match Player::new() {
                Ok(p) => self.player = Some(p),
                Err(e) => {
                    if !Api::co_san() {
                        self.mo_sau = Some(i);
                        self.bat_dau_cai();
                        self.error =
                            "Đang tải thư viện video (chỉ lần đầu), xong sẽ tự mở phim…".into();
                    } else {
                        self.error = format!("{e} – đang mở bằng trình phát khác.");
                        crate::phu_de_phim::mo_phim(&m.phim, m.phu_de.as_deref());
                    }
                    return;
                }
            }
            let (tron, lap) = (self.tron, self.lap);
            voi_phien(|p| {
                p.tt.tron = tron;
                p.tt.lap = lap;
            });
            if lap == 2 {
                let _ = self
                    .player
                    .as_ref()
                    .map(|p| p.cmd(&["set", "loop-file", "inf"]));
            }
        }
        let Some(p) = &self.player else { return };
        let Some(duong) = m.phim.to_str() else {
            self.error = "Đường dẫn không hợp lệ".into();
            return;
        };
        if let Err(e) = p.cmd(&["loadfile", duong, "replace"]) {
            self.error = e.to_string();
            return;
        }
        let _ = p.cmd(&["set", "pause", "no"]);
        // ảnh chụp lưu cạnh phim
        if let Some(d) = m.phim.parent().and_then(Path::to_str) {
            let _ = p.cmd(&["set", "screenshot-directory", d]);
        }
        let ten = m
            .phim
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tieu = chu_w(&format!("{ten} - Việt Hóa"));
        unsafe {
            let _ = SetWindowTextW(p.window, PCWSTR(tieu.as_ptr()));
            let _ = ShowWindow(p.window, SW_SHOW);
            let _ = SetForegroundWindow(p.window);
        }
        voi_phien(|ph| {
            ph.tieu_de = ten;
            ph.het_da_bao = false;
        });
        self.sub = m.phu_de;
        self.pending = self.sub.is_some();
        self.sub_da_nap = false;
    }

    fn ngau_nhien(&mut self, n: usize) -> usize {
        // xorshift: đủ cho chọn bài ngẫu nhiên
        let mut x = self.hat_giong.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.hat_giong = x;
        (x % n.max(1) as u64) as usize
    }

    /// Bài kế tiếp theo nút tròn / lặp. `tu_dong` = hết phim tự chuyển.
    fn bai_ke(&mut self, tien: bool, tu_dong: bool) -> Option<usize> {
        let n = self.hang_cho.len();
        if n == 0 {
            return None;
        }
        if self.tron && n > 1 {
            let mut i = self.ngau_nhien(n);
            if i == self.vi_tri {
                i = (i + 1) % n;
            }
            return Some(i);
        }
        if tien {
            if self.vi_tri + 1 < n {
                Some(self.vi_tri + 1)
            } else if self.lap == 1 || !tu_dong {
                (self.lap == 1).then_some(0)
            } else {
                None
            }
        } else {
            Some(if self.vi_tri == 0 {
                if self.lap == 1 {
                    n - 1
                } else {
                    0
                }
            } else {
                self.vi_tri - 1
            })
        }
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
            (Ok(()), Some(i)) => self.phat(i),
            (Ok(()), None) => self.error = "Đã cài thư viện. Hãy mở video.".into(),
            (Err(e), Some(i)) => {
                self.error = format!("{e} – đang mở bằng trình phát khác.");
                if let Some(m) = self.hang_cho.get(i) {
                    crate::phu_de_phim::mo_phim(&m.phim, m.phu_de.as_deref());
                }
            }
            (Err(e), None) => self.error = e,
        }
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
        // phụ đề Anh có sẵn trong file (mkv) không hiện cùng lúc với phụ đề Việt
        let _ = p.cmd(&["set", "secondary-sid", "no"]);
        self.sub_da_nap = true;
        Ok(())
    }

    pub fn seek(&mut self, ms: u64) {
        self.tua(ms as f64 / 1000.0);
    }

    /// Gọi mỗi khung hình của app: nạp phụ đề khi phim mở xong, xử lý nút bài trước/sau/hết phim.
    pub fn poll_close(&mut self, ctx: &egui::Context) {
        self.poll_job();
        if self.runtime_job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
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
        if self.player.is_none() {
            return;
        }
        if let Some((tron, lap)) = voi_phien(|p| (p.tt.tron, p.tt.lap)) {
            (self.tron, self.lap) = (tron, lap);
        }
        let yc = voi_phien(|p| std::mem::take(&mut p.yeu_cau)).unwrap_or_default();
        for y in yc {
            match y {
                YeuCau::Sau | YeuCau::HetPhim => {
                    if let Some(i) = self.bai_ke(true, y == YeuCau::HetPhim) {
                        self.phat(i);
                    }
                }
                YeuCau::Truoc => {
                    if let Some(i) = self.bai_ke(false, false) {
                        self.phat(i);
                    }
                }
                YeuCau::NapPhuDe => {
                    if let Some(s) = rfd::FileDialog::new()
                        .add_filter("Phụ đề", &["srt", "ass", "ssa", "vtt"])
                        .pick_file()
                    {
                        self.sub = Some(s.clone());
                        if let Some(m) = self.hang_cho.get_mut(self.vi_tri) {
                            m.phu_de = Some(s);
                        }
                        if let Err(e) = self.load_sub() {
                            self.error = e.to_string();
                        }
                    }
                }
            }
        }
        if let Some(p) = &self.player {
            if !unsafe { IsWindow(Some(p.window)) }.as_bool()
                || !unsafe { IsWindowVisible(p.window) }.as_bool()
            {
                self.player = None;
                self.pending = false;
                self.sub_da_nap = false;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
    }

    /// Nút tải thư viện video (khi chưa có) + lỗi gần nhất.
    pub fn ve_cai_dat(&mut self, ui: &mut egui::Ui) {
        if self.runtime_job.is_some() {
            ui.label("Đang tải và cài thư viện video (chỉ lần đầu)…");
        } else if !Api::co_san() && ui.button("Tải thư viện video (chỉ cần một lần)").clicked()
        {
            self.bat_dau_cai();
        }
        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::LIGHT_RED, &self.error);
        }
    }
}

#[cfg(test)]
mod hang_cho_tests {
    use super::*;

    fn pv(n: usize) -> Preview {
        Preview {
            hang_cho: (0..n)
                .map(|i| Muc {
                    phim: PathBuf::from(format!("{i}.mp4")),
                    phu_de: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn bai_ke_theo_lap_va_tron() {
        let mut p = pv(3);
        p.vi_tri = 2;
        assert_eq!(p.bai_ke(true, true), None); // hết danh sách, không lặp → dừng
        assert_eq!(p.bai_ke(true, false), None);
        p.lap = 1;
        assert_eq!(p.bai_ke(true, true), Some(0));
        p.vi_tri = 0;
        assert_eq!(p.bai_ke(false, false), Some(2));
        p.lap = 0;
        assert_eq!(p.bai_ke(false, false), Some(0));
        assert_eq!(p.bai_ke(true, false), Some(1));
        p.tron = true;
        for _ in 0..20 {
            let i = p.bai_ke(true, true).unwrap();
            assert!(i < 3 && i != 0);
        }
        p.xoa_hang_cho(0);
        assert_eq!(p.hang_cho.len(), 2);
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
