//! Cửa sổ xem thử bằng libmpv, nạp DLL lúc chạy.
use eframe::egui;
use std::{
    ffi::{c_char, c_void, CString},
    path::{Path, PathBuf},
};
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::{
    Foundation::{FreeLibrary, HMODULE, HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    },
    UI::WindowsAndMessaging::{
        BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow,
        IsWindowVisible, RegisterClassW, SetForegroundWindow, ShowWindow, SW_HIDE, WINDOW_EX_STYLE,
        WM_CLOSE, WNDCLASSW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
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
// Keep the host alive until libmpv has released its child rendering window.
unsafe extern "system" fn video_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

struct Player {
    api: Api,
    ctx: *mut c_void,
    window: HWND,
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            (self.api.end)(self.ctx);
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
        let class = w!("VietHoaVideoHost");
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(video_wndproc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
        }
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("Việt Hóa - Xem video"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
                100,
                100,
                960,
                540,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }?;
        let ctx = unsafe { (api.create)() };
        if ctx.is_null() {
            unsafe {
                let _ = DestroyWindow(window);
            }
            anyhow::bail!("Không khởi tạo được libmpv");
        }
        // đưa cửa sổ phim lên trên cùng (không để chìm sau cửa sổ app)
        unsafe {
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
        }
        let p = Self { api, ctx, window };
        for (k, v) in [
            ("wid", (window.0 as usize).to_string()),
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
                unsafe { (p.api.set)(ctx, k.as_ptr(), v.as_ptr()) } >= 0,
                "Không đặt được tùy chọn mpv"
            );
        }
        anyhow::ensure!(
            unsafe { (p.api.init)(ctx) } >= 0,
            "Không khởi động được libmpv"
        );
        Ok(p)
    }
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
}
pub struct Preview {
    player: Option<Player>,
    video: Option<PathBuf>,
    sub: Option<PathBuf>,
    error: String,
    delay: i32,
    auto: bool,
    pending: bool,
    runtime_job: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    /// che chữ phụ đề tiếng Anh dính sẵn trong hình bằng dải đen (chỉ khi có phụ đề Việt)
    pub che_bat: bool,
    /// dải che bắt đầu ở bao nhiêu % chiều cao hình
    pub che_tu: f32,
    che_da: (bool, f32),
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
            auto: false,
            pending: false,
            runtime_job: None,
            che_bat: true,
            che_tu: 86.0,
            che_da: (false, 0.0),
            sub_da_nap: false,
            mo_sau: None,
        }
    }
}
impl Preview {
    /// Che chữ Anh bằng nền lấy từ hình xung quanh (cần tắt giải mã phần cứng để bộ lọc ăn).
    fn ap_che(&mut self) {
        self.che_da = (self.che_bat, self.che_tu);
        let Some(p) = &self.player else { return };
        let vf = if self.che_bat && self.sub.is_some() {
            format!("lavfi=[{}]", crate::phu_de_phim::loc_che(self.che_tu))
        } else {
            String::new()
        };
        let _ = p.cmd(&["set", "hwdec", "no"]);
        if let Err(e) = p.cmd(&["set", "vf", &vf]) {
            self.error = e.to_string();
        }
    }

    /// Ghi phụ đề .ass (có dải đen che chữ Anh nếu bật) và trả đường dẫn; file khác .srt dùng nguyên.
    fn ghi_ass(&mut self) -> anyhow::Result<PathBuf> {
        let s = self
            .sub
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Chưa chọn phụ đề"))?;
        self.che_da = (self.che_bat, self.che_tu);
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
        std::fs::write(&out, crate::phu_de_phim::srt_sang_ass(text, None))?;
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
        self.player = Some(player);
        self.video = Some(p.to_owned());
        self.delay = 0;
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
        if self.player.is_some() && self.sub_da_nap && self.che_da != (self.che_bat, self.che_tu) {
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

    pub fn ve(&mut self, ui: &mut egui::Ui, video: Option<&Path>, sub: Option<&Path>) {
        ui.separator();
        ui.heading("Xem thử video");
        self.poll_close(ui.ctx());
        self.runtime_ui(ui);
        ui.checkbox(&mut self.auto, "Tự tìm phụ đề cùng tên");
        ui.checkbox(
            &mut self.che_bat,
            "Che chữ phụ đề tiếng Anh dính sẵn trong phim (dải đen, chỉ khi có phụ đề Việt)",
        );
        if self.che_bat {
            ui.add(
                egui::Slider::new(&mut self.che_tu, 70.0..=97.0)
                    .text("Dải che bắt đầu ở % chiều cao"),
            );
        }
        let mut open = None;
        if !ui.ctx().wants_keyboard_input() {
            if let Some(p) = &self.player {
                for (key, args) in [
                    (egui::Key::Space, vec!["cycle", "pause"]),
                    (egui::Key::ArrowLeft, vec!["seek", "-5"]),
                    (egui::Key::ArrowRight, vec!["seek", "5"]),
                    (egui::Key::Escape, vec!["set", "fullscreen", "no"]),
                ] {
                    if ui.input(|i| i.key_pressed(key)) {
                        if let Err(e) = p.cmd(&args) {
                            self.error = e.to_string();
                        }
                    }
                }
            }
        }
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
            ui.horizontal(|ui| {
                for (label, args) in [
                    ("Phát / tạm dừng", vec!["cycle", "pause"]),
                    ("Dừng", vec!["stop"]),
                    ("Tắt tiếng", vec!["cycle", "mute"]),
                    ("Toàn màn hình", vec!["cycle", "fullscreen"]),
                    ("Tắt phụ đề", vec!["set", "sid", "no"]),
                ] {
                    if ui.button(label).clicked() {
                        if let Err(e) = p.cmd(&args) {
                            self.error = e.to_string();
                        }
                    }
                }
            });
            let mut pos = p.number("time-pos").unwrap_or(0.0);
            let duration = p.number("duration").unwrap_or(0.0);
            if duration > 0.0
                && ui
                    .add(egui::Slider::new(&mut pos, 0.0..=duration).text("Giây"))
                    .changed()
            {
                let _ = p.cmd(&["seek", &pos.to_string(), "absolute+exact"]);
            }
            ui.label(format!("{pos:.1} / {duration:.1} giây"));
            let mut vol = p.number("volume").unwrap_or(100.0);
            if ui
                .add(egui::Slider::new(&mut vol, 0.0..=100.0).text("Âm lượng"))
                .changed()
            {
                let _ = p.cmd(&["set", "volume", &vol.to_string()]);
            }
            if ui
                .add(
                    egui::DragValue::new(&mut self.delay)
                        .speed(50)
                        .suffix(" ms"),
                )
                .changed()
            {
                let _ = p.cmd(&[
                    "set",
                    "sub-delay",
                    &(self.delay as f64 / 1000.0).to_string(),
                ]);
            }
            if ui.button("Đặt lệch về 0").clicked() {
                self.delay = 0;
                let _ = p.cmd(&["set", "sub-delay", "0"]);
            }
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
                if let Err(e) = p.cmd(&["sub-reload"]) {
                    self.error = e.to_string();
                }
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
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
