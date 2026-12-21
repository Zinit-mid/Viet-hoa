# Việt Hóa – ghi chú dự án

App Rust viết lại app Python "Dịch Game" (repo cũ Zinit-mid/DichGame, mã tham khảo ở `tham_khao\DichGame`).
Chuyển hết chức năng app cũ nhưng gọn hơn và bỏ các nút thử. Cập nhật lần cuối: 24/11/2026.

## Tiến độ

| GĐ | Nội dung | Trạng thái |
|---|---|---|
| 1 | Dịch màn hình (OCR, khung dịch, F6–F12) | Xong (c876f55) |
| 2 | Lõi `ViecDich` dùng chung (Claude theo lô / offline, bộ nhớ dịch) | Xong (c876f55) |
| 3 | Thư viện game (Steam / Epic / GOG / thêm tay) + Dò file chữ 9 định dạng | Xong (12f183d) |
| 4 | Crimson Desert: chữ (paz / paloc), gói DMM, mod túi đồ | Xong (4450b13) |
| 5 | Rise / TR2013 / Shadow: chữ, phụ đề .mul, lời thoại TextEntry, font Việt (Rise), cài / gỡ | Xong, chưa commit |
| 6 | Lồng tiếng + Clone giọng (VieNeu, Wwise cho CD, FSB4 cho TR; cài giọng TR2013 vào patch2_ENGLISH) | **Đang làm:** lõi VieNeu xong (`giong_vieneu.rs` + `scripts\tao_giong.py`, đã đọc thật 2 câu trên GPU). Wwise xong (`wwise.rs`: WAV→.wem→zip DMM, đã mã hóa thật 1 câu). Lồng tiếng Rise/TR2013 xong (`TombRaider::long_tieng`, `phien_am.rs`, `scripts\long_tieng_tr.py`; thử 16 đoạn đầu Rise, MP3 đóng được FSB4; chưa thử trong game, TR2013 chưa chạy thật). Giao diện lồng tiếng TR có trong thẻ game (chưa xem bằng mắt). Lồng tiếng CD xong phần code (`cd_giong.rs`: kế hoạch A/B đọc đúng 64.813 file .wem, giọng mẫu bằng vgmstream đã thử với Kliff; thẻ giao diện CD chưa xem bằng mắt; chưa chạy trọn A/B vì rất lâu, tự sửa giới tính F0 đã port, khớp 119/119 người với app cũ; chưa có học phiên âm bằng Claude). Clone giọng xong (`clone_giong.rs` + trang `trang_clone_giong.rs`: cắt/bỏ lặng/lọc 70 Hz/chuẩn hóa, nghe thử bằng VieNeu, lưu kho `giong_rieng`, gán `phan_bo.json`; đã thử thật 1 mẫu + 1 câu; chưa thử nút bấm). Xong GĐ6 phần code |
| 7 | Phụ đề phim (Whisper) + giọng đọc | Xong, chưa commit: `phu_de_phim.rs` + trang `trang_phu_de_phim.rs` (yt-dlp, faster-whisper GPU, dịch Claude/offline, .srt, mở VLC); đã chạy thật 60 giây phim (nghe 5 s, ra .srt Việt). Giọng đọc (edge-tts) có từ GĐ1 trong Dịch màn hình. Chưa thử tải link YouTube thật |

| 8 | Unreal Engine .pak (0.6.49) | `unreal_pak.rs` (đọc/ghi pak v3–11, zlib/gzip, không mã hóa; thử vòng tròn ghi→đọc) + `unreal.rs` (đọc `*.locres` tiếng Anh trong pak, mod `pakchunk99-viethoa_P.pak`, font Be Vietnam Pro cho `.ufont` đệm 0 đúng kích thước gốc). Thẻ trong `trang_viet_hoa/engine.rs`. **Chưa thử trên game thật** (Remnant...), chưa hỗ trợ Oodle / IoStore / pak mã hóa |

**Việc còn lại:**
- **Claude:** đường dịch bằng Claude chưa gọi thật lần nào (tránh tốn tiền).
- **Kiểm tra trong game thật:**
  - Crimson Desert: gói DMM và mod túi đồ.
  - TR2013 và Shadow: bản cài.
- **Rise:** gói mới giống từng byte gói app cũ đã cài, nên coi như đã kiểm.

## Quyết định kiến trúc

**Thư mục và dữ liệu**
- **Mọi thứ nằm trong `D:\Việt hóa`:**
  - `cong_cu` chứa Rust, Build Tools, python, ffmpeg…
  - `du_lieu` chứa cấu hình, bộ nhớ dịch, mục lục.
  - Không ghi gì vào `%APPDATA%` hay ổ C.
- **Tìm thư mục gốc** (`duong_dan::goc()`), theo thứ tự:
  1. Thư mục có `Cargo.toml`.
  2. Thư mục chứa exe.
  3. Nếu cạnh exe không có `cong_cu` thì dùng `D:\Việt hóa`, hoặc biến `VIET_HOA_GOC`.
  - Biến `VIET_HOA_DU_LIEU` đổi riêng thư mục dữ liệu, dùng khi kiểm thử.
- **Dữ liệu tương thích app cũ:**
  - Giữ đúng định dạng: bộ nhớ dịch, `cau_hinh.json`, mục lục `.mul` / TextEntry, `font_rottr.json`.
  - Giữ đúng tên gói mod (`viethoa_dichgame`), để hai app dùng chung dữ liệu và gỡ được gói của nhau.
- **Khóa API** chỉ nằm trong `du_lieu\khoa_api.txt`, không bao giờ đưa vào code hay repo.

**Dịch màn hình**
- Chụp màn hình bằng DXGI Desktop Duplication. GDI là dự phòng, kèm thời gian chờ khi lỗi (`quan_ly_chup`).
- Lớp phủ là cửa sổ layered, xuyên chuột và loại khỏi ảnh chụp (`WDA_EXCLUDEFROMCAPTURE`).
- Cửa sổ app được ẩn khỏi ảnh chụp khi đang dịch.
- Mỗi vùng chỉ dịch câu mới nhất.
- Thứ tự tra bản dịch:
  1. Bản Việt hóa
  2. Bản Claude đã lưu
  3. Từ điển menu
  4. Offline (quickmt qua `scripts\dich_offline.py`)
  5. Google

**Lõi dịch và game**
- **`viet_hoa::viec_dich::ViecDich`** là lõi dùng chung cho mọi game:
  - Claude chạy 4 luồng; mỗi lô tối đa 40 câu / 6.000 ký tự; có giới hạn USD mỗi lần.
  - Dịch offline giữ nguyên thẻ.
  - Hàm kiểm thẻ cắm vào được (`ViecDich::the`); Tomb Raider dùng `the_tr`.
- **Mỗi game có công cụ riêng** trong `src/viet_hoa/`:
  - Crimson Desert: `cd_dinh_dang`, `crimson_desert`.
  - Tomb Raider: `tiger`, `mul`, `font_viet`, `font_rottr`, `tomb_raider`.
  - Mọi game khác: `do_file` (Dò file chữ).
- **Không sửa file gốc của game:**
  - Crimson Desert: xuất zip cho DMM.
  - Rise / Shadow: gói mod riêng; gỡ = xóa gói.
  - TR2013: buộc phải tạo lại `patch2`, nhưng giữ bản gốc `bigfile._orig.patch2.000.tiger`.
  - Dò file chữ: sao lưu trước khi ghi và luôn dịch từ bản gốc.
- **Giọng đã lồng của app cũ** (`<ổ>:\DichGame_LongTieng\RotTR|TR2013\mp3`) được cài kèm khi cài Rise, để không mất lồng tiếng.

**Giao diện**
- egui (`eframe` 0.31), tắt lưu trạng thái cửa sổ.
- Việc nặng chạy nền qua `chay_nen`, có thanh tiến trình và nút Dừng.
- Font giao diện không có ký tự ✓ → ✗; dùng chữ thường thay thế.

## Cách kiểm thử

**Lệnh chung**
- `cargo test --release` chạy test thường.
- Các test `#[ignore]` chạy với dữ liệu thật, qua biến môi trường. Ví dụ:
  - `CD=<thư mục game> cargo test -- --ignored doc_that`
  - `TR=<thư mục> LOAI=rise|tr2013|shadow cargo test -- --ignored cai_that` (thêm `CHI_NAP=1` để chỉ đọc, `GO=1` để thử gỡ)

**Cài vào game**
- **Không cài thử vào thư mục game thật.** Tạo thư mục giả trên cùng ổ bằng liên kết cứng (`New-Item -ItemType HardLink`).
- **Ngoại lệ:** file bị ghi đè trực tiếp (vd `patch2.000.tiger`) phải chép thật, không dùng liên kết cứng.
- **So với app cũ:** chạy code Python trong `tham_khao\DichGame` bằng `cong_cu\python`, với `APPDATA` trỏ vào dữ liệu thử, rồi so kết quả từng byte. GĐ4–5 đã khớp.

**Giao diện**
- Phím giả lập từ shell không tới được bộ bắt phím của app. Dùng tùy chọn khởi động `--dich` / `--f12`, và bấm chuột bằng `SendInput`.

## Dùng độc lập (GĐ8, chưa commit)

Mục tiêu: thao tác hoàn toàn trên app, không cần Claude Code; Claude API chỉ là tùy chọn (mặc định dịch offline).
- **Sửa bản dịch** (`trang_sua_dich.rs`): sửa từng câu, tìm & thay hàng loạt, từ điển `tu_dien.json` (tên riêng + sửa bản dịch) áp cho mọi lần dịch sau (`dich::ap_dung_sua` trong `viec_dich`).
- **Làm tự động** (`tu_dong.rs` + `trang_tu_dong.rs`): một nút dịch → lồng tiếng → cài cho CD / Rise / TR2013 / Shadow / game khác (dò file chữ). Đã chạy thật trên game giả (10 câu dịch offline rồi ghi).
- **Lồng tiếng chung** (`long_tieng_chung.rs` + `trang_long_tieng.rs`): game có file thoại rời wav/ogg/mp3/flac/opus; ghép chữ theo tên file hoặc CSV, giọng nhái gốc hoặc từ kho, mã hóa lại bằng ffmpeg, cài/gỡ có sao lưu. Đã thử thật 3 file ogg, gỡ trả đúng từng byte. Chưa thử trên game thật.
- **Đóng gói**: `scripts\dong_goi.ps1` → `dist\VietHoa_<ver>.zip` (exe + scripts + hướng dẫn, 5,6 MB). Script nhúng trong exe, tự chép ra `scripts\` khi chạy ở máy khác (thư mục không có Cargo.toml). VieNeu fallback sang `cong_cu\python` nếu máy không có app VieNeu. Chưa có tự cập nhật.
## Cập nhật + tiến trình (GĐ9)
- **Cập nhật** (`cap_nhat.rs`): app kiểm tra ngầm bản mới trên GitHub Releases `Zinit-mid/Viet-hoa` (thanh bên báo "Có bản mới"), Cài đặt > CẬP NHẬT tải `VietHoa.exe`, đổi tên exe đang chạy thành `.cu`, mở lại. Phát hành: tăng version trong `Cargo.toml`, commit, `git tag vX.Y.Z`, `git push origin vX.Y.Z` → `.github/workflows/phat_hanh.yml` build + đính kèm `VietHoa.exe` và zip. Đã thử thật v0.1.0 → v0.1.1.
- **Thanh tiến trình toàn cục** (`tien_trinh.rs`): ở đầu cửa sổ mọi trang khi có việc nền (tên, thời gian, %, nút Dừng; chưa biết % thì thanh chạy). Trang mới có việc nền: gọi `tien_trinh::dang_ky(...)` trong `giao_dien::App::moi`.
- Exe người dùng chạy là `D:\Việt hóa\VietHoa.exe` (lối tắt Desktop trỏ vào đây): sau khi build phải chép `target\release\VietHoa.exe` đè lên (hoặc dùng nút cập nhật).

## Thuyết minh phim (GĐ10)
`thuyet_minh.rs` + `scripts\thuyet_minh.py` + thẻ THUYẾT MINH trong trang Phụ đề phim: đọc phụ đề Việt bằng 1 trong 6 giọng VieNeu dựng sẵn (Thiện Minh, Thái Sơn, Đức Trí, Ngọc Linh, Mỹ Duyên, Thục Đoan), có cảm xúc bằng 2 cách kết hợp: (1) nhấn nhá theo câu (đoán cảm xúc từ dấu câu/từ khóa → to nhỏ, nhanh chậm, cao thấp), (2) bộ giọng 3 mẫu bình thường/gấp rút/buồn cho mỗi giọng (`du_lieu\giong_thuyet_minh\<giọng>\`). Đặt đúng thời điểm, ép nhịp, trộn bằng ffmpeg (sidechain hạ tiếng gốc) ra `<phim>_thuyetminh.mp4` + `_giong.m4a`. Đã thử thật 75 giây phim: 7 dòng, đúng thời điểm, hình giữ nguyên. Giới hạn: VieNeu không có nút chỉnh cảm xúc thật nên mức "diễn" vừa phải; chưa nghe đánh giá bằng tai.

## Giọng mẫu (menu chính)
`trang_giong_mau.rs`: thư viện giọng (kho `giong_rieng`): thêm nhiều file / cả thư mục cùng lúc (`clone_giong::nhap_nhieu`), bộ 3 mẫu `Tên__1_binh_thuong / __2_gap_rut / __3_buon` tự gom thành một giọng có cảm xúc (`Tên.wav` + `Tên_gap_rut.wav` + `Tên_buon.wav`; mẫu số `chinh` làm giọng chính, mặc định 2), thêm giọng dựng sẵn VieNeu vào kho, nghe, xóa. Thuyết minh phim chọn được giọng trong kho.

## Giao diện mới (theo GiaoDien_VietHoa_ChoClaudeCode.md, dựng bằng egui)
- `kieu.rs`: nền tối + 3 vệt sáng (tắt được ở Cài đặt > Giao diện), mặt kính, font IBM Plex nhúng trong exe (`assets/fonts/IBMPlex*.ttf`, OFL), cỡ chữ ≥ 14, nút viên thuốc, **nút tiến độ đổ màu theo % thật** (`kieu::nut_tien_do(ui, khoa, nhãn, động từ, màu, bật)` đọc từ `tien_trinh`), công tắc, chip, khối kính (`kieu::khoi`). Màu: Việt hóa = tím, Lồng tiếng = cam, Phụ đề = vàng, Dò file = xanh biển.
- Khung (`giao_dien.rs`): thanh trên (logo + 6 mục lớn + nút Dịch cả màn hình), cột trái "Mục con" (bấm = cuộn tới khối), giữa = trang, cột phải "Việc đang chạy" + "Kho giọng" (ẩn khi cửa sổ < 1280 điểm, thay bằng dải đầu cửa sổ).
- Lưu ý egui: `Color32::from_rgba_unmultiplied` nhân alpha trong không gian tuyến tính nên màu mờ bị sáng; dùng `kieu::rgba(...)`.
- Chưa làm: bảng "Vùng dịch" dạng bảng, 4 thẻ phát sáng ở Dịch màn hình, ô xem trước, blur kính thật (egui không có).

- Icon: `assets/icon.ico` (exe, qua `build.rs` + winresource), `assets/icon_128.rgba` (cửa sổ/taskbar), `assets/icon_64.rgba` (logo thanh trên). Bảng màu thêm tím (vệt sáng, mặt kính, nút, công tắc) cho đỡ nhợt.

## VIỆC TIẾP THEO (làm tuần sau): trình xem video trong app
Mục tiêu: xem phim ngay trong app sau khi đã tạo phụ đề + thuyết minh/lồng tiếng.
- **Cách chọn (đang nghiêng):** nhúng libVLC vào một khung của cửa sổ (HWND con), nạp `cong_cu\vlc\libvlc.dll` bằng `libloading` (~15 hàm FFI, không thêm crate nặng). Thanh điều khiển vẽ bằng egui NGOÀI khung hình (cửa sổ con không bị egui đè lên). Cách 2 (libVLC vẽ từng khung lên texture egui, nút đè lên hình được) nặng hơn; cách 3 (tự giải mã ffmpeg) không đáng.
- **Cần hỏi người dùng:** có cần thanh điều khiển ĐÈ LÊN hình (kiểu YouTube) không? Có → phải dùng cách 2.
- **Việc cần làm trước:** `thuyet_minh.rs` hiện xuất mp4 chỉ 1 đường tiếng đã trộn. Đổi thành mp4 nhiều đường tiếng (gốc / trộn thuyết minh / riêng giọng thuyết minh) + nhúng .srt, để player đổi đường tiếng gọn.
- **Tính năng:** chọn phim đã xử lý từ danh sách; phụ đề Việt bật/tắt + cỡ chữ; đổi tiếng gốc ↔ thuyết minh; tua, tốc độ, toàn màn hình, nhớ vị trí xem dở. Thêm vào mục lớn "Phụ đề phim" (mục con "Xem phim").
- Mở phim hiện dùng VLC ngoài (`phu_de_phim::mo_phim`).

## Trạng thái cuối phiên (24/11/2026)
Giao diện mới (kính tối tím hơi đen, nút neon, thanh trượt, viền đổi màu), trang Giọng mẫu, thuyết minh phim, cập nhật tự động, đã đẩy GitHub (main). Bản phát hành mới nhất là v0.1.1; từ đó đến nay CHƯA gắn tag mới (nút cập nhật chưa thấy giao diện mới) – khi muốn phát hành: tăng version trong Cargo.toml, commit, `git tag vX.Y.Z`, `git push origin vX.Y.Z`.

## v0.1.3 (27/11/2026) – sửa theo báo lỗi
- **Claude bật/tắt:** `claude::co_khoa()` chỉ xét có mã + mã chưa bị từ chối (Việt hóa, phụ đề phim dùng cái này); `claude::co_bat()` thêm công tắc BAT, chỉ dùng cho dịch màn hình trực tiếp. `ly_do_khong_dung()` cho thông báo đúng.
- **Dịch chừa câu:** `ViecDich::chay_claude` chạy 3 vòng (lô 40 → lô 8 có nhắc thẻ → từng câu); `chay_offline` thử lại câu hỏng bằng Google (vẫn giữ thẻ). `viec.loi` = số câu còn lại (không cộng dồn); danh sách ghi ở `cau_chua_dich.txt` cạnh bộ nhớ dịch của game.
- **Phụ đề phim:** nút Dừng giết tiến trình Python ngay (luồng canh riêng); Whisper nạp `local_files_only` trước (không hỏi mạng); tải YouTube thử 3 cách, tự bỏ cách bị kẹt 45 giây.
- **Bản đồ Crimson Desert** (`trang_ban_do.rs`, chuyển từ ban_do_cd.py) + nút **Xuất bảng thú cưỡi** (`crimson_desert::xuat_bang_thu_cuoi`, chỉ đọc game).
- **Chưa làm:** mod "dễ bắt ngựa" (timeScale trong `rodeominigameview` nhóm 0012) chưa có trong app – cần file `ui_rodeominigameview*.uibinary/.html` xuất ra để vá; app cũ cũng chưa có.
- Phát hành: đẩy `main` có version mới trong Cargo.toml là workflow tự build + đăng Release (không cần tag).

## v0.4.0 (28/11/2026) – AI local thông minh hơn
- Dịch / soát bản dịch gửi kèm `huong_dan` của game/phim, tên riêng (BangTen + tu_dien.json) và ví dụ văn phong. Chưa có tên người nói ở đường dịch này.
- Dùng `format` (JSON schema) của Ollama; lỗi HTTP thì gọi lại kiểu thường.
- Trợ lý chat + giải thích lỗi đọc `src/huong_dan_chat.md` (nhúng trong exe). Đổi tên nút thì sửa file này.
- Bật suy luận cho chia người nói và giải thích lỗi, hỏng thì tự gọi lại không suy luận. num_ctx chung 8192.

## v0.5.0 (28/11/2026) – Làm tự động: dịch → AI soát → lồng tiếng
- `ViecDich::ai_soat`: câu đã soát ghi ở `ai_da_soat.json`; bản trước khi AI sửa lần đầu ở `bo_nho_dich.json.truoc_ai`; bỏ qua câu sửa tay (so với `.truoc_sua`).
- Báo cáo trước/sau: Desktop `AI_soat_<game>.csv`. Mặc định tắt; "dừng để xem" mặc định bật.
- Giới hạn: file giọng đã tạo không tự đọc lại khi chữ đổi.

## v0.6.0 (28/11/2026) – Kho kiến thức
- `kho_tim.rs` (chỉ std, thử bằng `rustc --test`), `kho_kien_thuc.rs` (lưu `du_lieu\kho_kien_thuc.json`, bản trước ở `.json.bak`; file hỏng thì không ghi đè), `trang_kho.rs`.
- Dịch / soát: nối phần liên quan vào `huong_dan` (≤ 1800 ký tự); chat / giải thích lỗi ≤ 2500 ký tự. `ViecDich.ten_game` quyết định mục nào được dùng.
- Dòng "Tài liệu đã gửi kèm" do app ghi, không chứng minh AI đã dùng.
- Chưa thử với Ollama thật và trên Windows.

## v0.6.4 – Clone giọng
- Giọng mẫu lưu mono 48 kHz (trước 24 kHz), đổi tần số bằng sinc có cửa sổ; tối đa 8 giây (VieNeu v3 Turbo chỉ dùng 8 s đầu – xem `_MAX_REF_SECONDS` trong mã VieNeu). Giọng đã có trong kho không tự đổi: muốn 48 kHz phải thêm lại từ file gốc.
- Trang Clone giọng: nghe đoạn gốc đã chọn, công tắc khử ồn (`khu_on` trong viec.json, chỉ đọc thử; lồng tiếng giữ mặc định), nghe lại 2 bản đọc thử gần nhất.
- Chưa xác nhận sửa được lỗi giọng miền Nam đọc ra giọng Bắc. Chưa thử giao diện trên Windows.

## v0.6.5 – Cửa sổ
- Lần mở đầu `App::xep_cua_so` thu cửa sổ cho vừa màn hình (chừa thanh tác vụ) và đặt giữa màn hình; đang phóng to thì giữ nguyên. Trước đó cửa sổ 1480×880 mở lệch xuống dưới nên phần đáy (thanh trạng thái, cuối trang) tràn khỏi màn hình 3440×1440 scale 150%. Chưa thử trên Windows.

## v0.6.6 – Thuyết minh nhiều giọng
- Danh sách "người nói từng dòng" (hộp cuộn nhỏ chỉ thấy vài dòng) chuyển sang cửa sổ riêng `cua_so_nguoi_tung_dong` mở bằng nút "Chọn người nói từng dòng (N dòng)...", kéo to được. Chưa thử trên Windows.

## v0.6.7 – Phụ đề phim / thuyết minh
- Trình xem libmpv của app là mặc định: "Mở phim", mở tự động sau khi tạo phụ đề, "Mở phim thuyết minh" đều dùng `Preview::mo` (thiếu thư viện thì tự tải rồi mở; lỗi khác mới mở VLC / trình mặc định). Cửa sổ phim được đưa lên trên cùng. Việc nền mở phim qua `Tt.cho_mo`, giao diện mở ở `poll_video`.
- Lỗi cũ: bắt đầu thuyết minh / AI soát phụ đề đặt lại `Tt` làm mất phim + phụ đề → nút Mở phim tắt, phụ đề không nạp. Nay `bat_viec_giu_phim` giữ lại.
- Dải đen che chữ Anh dính sẵn trong phim (`Preview.che_bat/che_tu`, mpv `vf=lavfi drawbox`, chỉ khi có phụ đề Việt) và khi xuất.
- Nút "Xuất phim ra thư mục..." (`Studio::xuat_nhanh`): ffmpeg in phụ đề Việt vào hình (libx264 crf 20), file `<tên>_vietsub.mp4`; "Xuất phim thuyết minh ra thư mục..." chép file.
- Whisper: VAD thoáng hơn + `no_speech_threshold` 0,8 / `log_prob_threshold` -1,5 để ít thiếu dòng.
- Thuyết minh: khung đọc = nhịp thoại gốc ×1,25 + 0,4 s (trước: tới lúc dòng sau bắt đầu), nén tối đa 1,6×, lùi tối đa 1,2 s (trước 2,5 s).
- Chưa thử trên Windows / với phim thật; chưa nghe đánh giá độ khớp.

## v0.6.8
- Sửa: Xuất phim / Xuất và ghép video báo "Thiếu FFmpeg" vì tìm `cong_cu\ffmpeg\ffmpeg.exe`; đúng là `cong_cu\ffmpeg\bin\ffmpeg.exe` (`video_studio::tim_ffmpeg`, thử cả hai).
- Sửa: mở phim từ trang Phụ đề phim không nạp phụ đề Việt (việc nạp `pending` chỉ chạy ở trang Video) → chuyển vào `Preview::poll_close`. Mở lại app vẫn tìm lại phim + `<phim>.srt` đã tạo (`video_hien_tai`).

## v0.6.10
- Che chữ Anh dính sẵn trong phim bằng NỀN LẤY TỪ HÌNH (không phải khung đen): `phu_de_phim::loc_che` cắt dải 3% ngay trên mức `che_tu`, kéo giãn xuống đáy, làm mờ (gblur) rồi overlay. Đã thử ffmpeg thật trên ảnh mẫu.
- Xuất phim: `-vf <loc_che>,subtitles=sub.ass`. Trình xem: `ap_che` đặt `hwdec=no` + `vf=lavfi` (đổi hwdec vì bộ lọc không ăn khi giải mã phần cứng); phụ đề srt → `tam\phu_de_xem.ass` (`srt_sang_ass`, tùy chọn dải đen vẫn còn nhưng không dùng).
- Chưa thử trong trình xem trên Windows.

## v0.6.11
- Trình xem video kiểu VLC (`video_preview.rs`): thanh tua kéo được, giờ dạng h:mm:ss, nút lùi/tới 1 phút / 10 s / 3 s, phát/tạm dừng (hiện trạng thái), dừng, khung trước/sau, tốc độ 0,25–3× (chậm hơn / nhanh hơn / thường), âm lượng tới 200%, toàn màn hình, luôn trên cùng, chụp ảnh (png cạnh phim), lặp A-B, lặp cả phim, tỉ lệ khung, phóng to/thu nhỏ, xoay, đổi luồng tiếng, đổi/ẩn phụ đề, cỡ chữ phụ đề, lệch phụ đề + lệch tiếng. Phím tắt kiểu VLC khi app được chọn; trên cửa sổ phim bật OSC + phím mặc định của mpv (`osc`, `input-default-bindings`, `input-vo-keyboard`, đặt không bắt buộc – libmpv thiếu thì bỏ qua). `hwdec=no` ngay từ đầu.
- Che chữ Anh: bỏ cách kéo giãn dải 3% (gây "đường kẻ ngang", dùng `scale2ref` đã bị bỏ ở FFmpeg mới). `phu_de_phim::Che {tu, den, mo}` (mặc định 78–97%, nhòe): cắt đúng dải, `gblur=sigma=28:steps=4` + `eq` tối đi rồi overlay chỗ cũ, hoặc `drawbox` đen. Có khung đỏ để căn, lưu vào `che_phu_de.json`. Phụ đề Việt đặt vào dải (`srt_sang_ass(srt, Some(den))` → MarginV). Tắt `secondary-sid`. Đã thử ffmpeg thật 1080p: chữ Anh biến mất, chữ Việt nằm trong dải.
- Thuyết minh: khung đọc = thoại gốc + 0,3 s (không lấn câu sau), nén tối đa 1,75×, trễ tối đa 0,5 s (trước 1,2 s), bỏ lặng đầu mỗi đoạn giọng, id đoạn giọng gồm cả khung (đổi khung thì đọc lại). Ô "Giọng đọc sớm / muộn" (Tuy::lech). Mở phim thuyết minh có phụ đề Việt; chép `<phim>_thuyetminh.srt`; "Xuất phim thuyết minh" = giọng + phụ đề Việt in vào hình + che chữ Anh (`xuat_nhanh`).
- Chưa thử trên Windows.

## v0.6.12 (sửa theo phản hồi thử 0.6.11)
- Người dùng báo: trình phát vẫn không có nút (các nút egui chỉ nằm ở trang Video, mở phim từ trang Phụ đề phim thì không thấy; OSC của mpv không hiện), mất tiếng, dải nhòe + khung đỏ che mất phim, trang Phụ đề phim bị cắt khi cửa sổ nhỏ.
- Thanh điều khiển kiểu VLC vẽ NGAY TRONG cửa sổ phim (GDI, `video_preview.rs`: `bo_cuc`, `ve_thanh`, `video_wndproc`): thanh tua kéo/bấm được, giờ, tốc độ, âm lượng; nút lùi/tới 1 phút/10 s/3 s, phát/tạm dừng, dừng, chậm/1×/nhanh, nhỏ/to tiếng, tắt tiếng, ẩn phụ đề, đổi tiếng, chụp ảnh, toàn màn hình (tự làm: WS_POPUP phủ màn hình; nhấp đúp / F / Esc của mpv đồng bộ qua thuộc tính `fullscreen`). Nút tự xuống dòng khi cửa sổ hẹp. Phím tắt trên cửa sổ, lăn chuột trên thanh = âm lượng. mpv vẽ vào cửa sổ con `VietHoaVideoArea`; trạng thái đọc mỗi 250 ms bằng WM_TIMER (không phụ thuộc app). `Core` (Rc) giữ ngữ cảnh mpv, `PHIEN` (thread_local) cho wndproc. OSC tắt.
- Tiếng: đặt `volume=100`, `mute=no`, `aid=auto`; nhật ký mpv ở `du_lieu\tam\mpv.log` để dò nếu vẫn mất tiếng.
- Xóa chữ Anh kiểu mới (mặc định, `Che.kieu = 0`): chỉ xóa nét chữ sáng có viền tối trong vùng 70–98% (mặt nạ: sáng >190 VÀ gần điểm tối <80 sau 4 lần erosion, nới 8 lần dilation), tô lại bằng làm mờ có chuẩn hóa (blend multiply / divide), phần phim khác giữ nguyên, vùng trắng lớn không bị đụng. ~37 khung/giây 1080p trên 4 lõi. Kiểu 1 = nhòe dải, 2 = dải đen. Khung đỏ + thanh vùng nằm trong mục thu gọn. Cài đặt lưu `che_chu_anh.json` (đổi tên để bỏ cài đặt cũ 78–97%). mpv nhận đồ thị bằng `lavfi=graph=%len%...`.
- Trang Phụ đề phim: các hàng nút dùng `horizontal_wrapped`, ô link co theo bề rộng → thu nhỏ cửa sổ vẫn thấy đủ.

## v0.6.13 (người dùng chọn: AI xóa chữ + trình phát kiểu Media Player)
- Người dùng: lớp xóa chữ 0.6.12 làm nhòe vùng sáng (ga giường, da, logo) → bỏ hẳn mọi kiểu che (`loc_che`, `Che.kieu/den`, khung đỏ, che khi xuất phim). `Che` giờ chỉ còn `tu` (% chiều cao bắt đầu vùng chữ Anh) cho AI.
- Xóa phụ đề Anh in sẵn trong hình bằng AI: `xoa_phu_de.rs` gọi video-subtitle-remover (YaoFANGUK, Apache-2.0, commit e109b9dd) chế độ `sttn-auto` (CUDA). Lần đầu tự cài vào `cong_cu\vsr`: Python 3.12 embed + get-pip + mã nguồn (codeload zip, có sẵn mô hình) + paddlepaddle 3.0 (CPU) + torch 2.7.0/torchvision 0.22.0 cu126 + requirements (~4–5 GB). Nhật ký `cong_cu\vsr\nhat_ky.txt`. Ra `<tên>_khongsub.mp4` cạnh phim, app dùng phim này cho Mở / Xuất / Thuyết minh; giữ khóa GPU `KhoaLongTieng`.
- Thanh điều khiển cửa sổ phim kiểu Media Player Windows 11: thanh tua mảnh + giờ hai đầu; giữa: ngẫu nhiên, trước, lùi 10 s, nút Phát tròn viền cam, tới 30 s, sau, lặp; phải: phụ đề, âm lượng, toàn màn hình, cửa sổ nhỏ trên cùng, "…" (menu: tốc độ, đổi tiếng, lệch tiếng/phụ đề, chụp ảnh, A-B, khung hình, tỉ lệ, xoay, luôn trên cùng). Biểu tượng font Segoe Fluent Icons / MDL2 (`kieu::bieu_tuong`). Nút tự thu nhỏ khi cửa sổ hẹp.
- Trang Trình phát video = thư viện kiểu Media Player (`thu_vien_phim.rs`): Trang chủ (gần đây, ảnh thu nhỏ bằng ffmpeg rgba 320x180), Thư viện video / nhạc (quét Videos, Music + thư mục thêm), Hàng chờ phát, Danh sách phát, tìm kiếm, Mở file; lưu `du_lieu\thu_vien_phim.json`. Thanh phát nhỏ ở đáy app khi ở trang này hoặc đang phát.


## v0.6.14
- Người dùng thử 0.6.13: nút Xóa phụ đề tiếng Anh báo lỗi. Nhật ký `cong_cu\vsr\nhat_ky.txt`: `main.py` của video-subtitle-remover từ chối file vì đuôi không nằm trong danh sách của nó (`is_video_or_image`), rồi tự lỗi `NameError: video_path`. Sửa: file có đuôi khác danh sách (.ts, .m2ts, không đuôi…) được FFmpeg đóng gói lại sang `cong_cu\vsr\tam_vao.mkv` (`-c copy`, không nén lại) trước khi đưa cho AI, xong thì xóa. ffprobe tìm cạnh ffmpeg của app.

## v0.6.15
- Người dùng: xóa phụ đề AI 20 phút mới được 1% (phim 22 phút), dấu hiệu chạy bằng CPU thay vì RTX 3060. Sửa (`xoa_phu_de.rs`):
  - Trước khi xóa, `bao_dam_gpu` chạy Python kiểm tra `torch.cuda.is_available()`. Nếu chưa được thì cài lại torch 2.7.0 / torchvision 0.22.0 cu126 (`--force-reinstall --no-deps`). Vẫn không được thì dừng, báo lý do và bảo cập nhật driver NVIDIA, không chạy CPU.
  - Trong lúc chạy hiện tên card, % và thời gian còn lại, đọc từ dòng tqdm (`con_lai`).

## v0.6.16
- Người dùng hỏi cách nhanh hơn xóa chữ AI: phim có phụ đề Anh RỜI trong file thì tách ra dịch, bỏ đường Anh. `phu_de_phim.rs`: `tach_phu_de_anh` chạy ffprobe lấy các đường phụ đề, chọn đường tiếng Anh dạng chữ (subrip/ass/ssa/mov_text/webvtt; dạng ảnh PGS/VobSub không dùng), ffmpeg `-map 0:N -c:s srt` ra `phu_de_anh_trong_phim.srt`, `doc_srt` đọc (bỏ thẻ `<i>`/`{\an8}`, gộp dòng). Từ 20 dòng trở lên thì `tai_va_nghe` dùng luôn, bỏ bước Whisper; không có thì nghe bằng AI như cũ.
- Đường phụ đề Anh trong file không hiện ở trình phát (phụ đề Việt được chọn chính) và không đi vào phim xuất / thuyết minh (chỉ lấy `0:v:0` và âm thanh).
- Phim in chữ thẳng vào hình (hard sub) vẫn phải dùng AI xóa chữ.

## v0.6.17
- Người dùng chọn thêm "chế độ nhanh" cho xóa chữ AI (xếp trên 0.6.16). Công tắc trong khối "XÓA PHỤ ĐỀ TIẾNG ANH…" (`Che.nhanh`, lưu `che_chu_anh.json`): bật thì chạy video-subtitle-remover với `--inpaint-mode sttn-det` (dò chữ bằng Paddle trên CPU rồi chỉ vẽ lại khung có chữ), tắt thì `sttn-auto` (mọi khung, chậm hơn nhưng chắc). Chưa đo thật trên máy người dùng: phim thử là 22 phút, 41.202 khung, `sttn-auto` ~12 khung/giây ≈ 1 giờ.

## v0.6.18
- Người dùng chọn cách 1 + 2 để AI nhận nam / nữ chính xác hơn khi thuyết minh nhiều giọng. Trước đây phim chỉ dùng AI chữ (qwen3) đoán nam / nữ từ lời thoại. Nay `gioi_tinh_giong.rs`: sau khi AI chia, tách tiếng phim (FFmpeg 16 kHz), đo cao độ F0 từng câu (`cd_giong::cao_do`, như bên game) và cho mô hình `moorlee/gender-voice-classifier-ecapa` (ECAPA + logistic, ghim revision) nghe qua `scripts\gioi_tinh_giong.py`. Chỉ khi cả F0 và mô hình ĐỀU nói ngược nhãn AI thì mới đổi (cả nhân vật nếu ≥3 câu đo được; từng dòng lẻ nếu mô hình rất chắc ≥92% và F0 không phản đối). Hai bên bất đồng thì giữ nhãn AI và báo để người dùng tự sửa.
- Công tắc "Nghe giọng thật để sửa nam / nữ" cạnh nút "2. AI chia người nói" (mặc định bật). Lần đầu tự `pip install speechbrain scikit-learn joblib huggingface_hub` và tải ~100 MB mô hình; lỗi gì thì chỉ dùng F0 và nói rõ.
- File .pkl của mô hình được nạp bằng bộ nạp giới hạn lớp (chỉ StandardScaler / LogisticRegression / mảng số), gặp thứ lạ thì từ chối; đòi `clf.classes_ == [0, 1]` mới tin cột "nữ".
- CHƯA thử trên giọng thật: định dạng .pkl, thứ tự lớp và ngưỡng đều lấy từ mô tả của tác giả (sandbox không vào được huggingface.co). Phần quyết định (`sua_nhan`) có test.

## v0.6.19
- Người dùng muốn tự chọn thư mục xuất gói. Crimson Desert, khối "GÓI CHO DMM": thêm 2 ô chọn "Gói Việt hóa chữ" / "Gói lồng tiếng (A + B)" và nút "Xuất gói ra thư mục..." (hộp thoại chọn thư mục, mặc định mở ở Desktop). Gói chữ được ghi mới bằng `xuat_goi` thẳng vào thư mục đã chọn (0 câu thì không để lại zip rỗng); gói lồng tiếng chép `LongTieng_NhanVat.zip` / `LongTieng_DanThuong.zip` từ Desktop (chép ra `.zip.tam` rồi đổi tên). Thiếu gói nào thì báo "Chưa có: …", không có gói nào thì báo lỗi. Nút cũ "Xuất gói Việt hóa ra Desktop" và nơi lồng tiếng ghi gói (Desktop) giữ nguyên. Chưa thử bấm trên Windows.

## v0.6.20 (tích hợp 4 repo mã nguồn mở, xem GIAY_PHEP_BEN_THU_BA.md)
- Người dùng duyệt trước tích hợp repo số 1–4 trong báo cáo tìm repo (04/12). Mỗi phần có đường lùi, không đổi cách làm cũ khi cách mới lỗi.
- **wemkit (MIT)**: phần MÃ HÓA của wemkit vẫn gọi WwiseConsole nên KHÔNG thay được Wwise – giữ nguyên `wwise.rs`. Lấy phần GIẢI MÃ: `wem_giai_ma.rs` (crate ww2ogg + lewton) giải .wem → WAV ngay trong app. `cd_giong::giai_ma_wem` dùng vgmstream trước như cũ; thiếu vgmstream hoặc vgmstream lỗi thì giải mã trong app (giọng mẫu, đo cao độ). Đã thử 2 file .wem thật của Crimson Desert (trong bộ test của crimsonforge): 24 kHz mono, bộ mã aoTuV, 3,76 s / 2,24 s khớp ffprobe, F0 119 / 104 Hz (giọng nam nhm_).
- **crimsonforge (MIT)**: `cd_giong::gioi_theo_ten` – tên giọng dân thường có mã giới (nhm/ndm/ngm/ntm = nam, nhw/ndw/ngw/ntw = nữ). `sua_gioi_tinh` vẫn theo cao độ khi rõ ràng (≤160 Hz nam, ≥175 Hz nữ); chỉ khi không đo được / lưng chừng mới theo mã trong tên. `doi_gioi_tinh_X.txt` ghi "theo mã giới tính trong tên giọng". Không lấy phần ghi PAMT/PAPGT (app chỉ xuất zip cho DMM, không ghi `meta/0.papgt` – lưu ý game 2.04+).
- **Crimson Desert Localization Builder (MIT)**: so danh mục chữ (catalog diff). Mỗi lần đọc chữ game lưu `du_lieu\viet_hoa_game\crimson_desert\danh_muc_en.tsv` (file/khóa → md5); game cập nhật thì thẻ VIỆT HÓA CHỮ báo số câu mới / đổi / bị bỏ, danh sách ở `thay_doi_ban_game.txt`. Câu mới / đổi tự nằm trong số "còn" (bộ nhớ dịch tra theo nguyên văn). KHÔNG làm: thay font gói 0012 và cài thẳng vào game (ghi PAMT/PAPGT) – cần thử trong game, rủi ro game không mở.
- **python-audio-separator (MIT)**: công tắc "Tách giọng gốc khỏi nhạc nền (AI)" khi tạo thuyết minh (mặc định tắt). `scripts\tach_giong.py`: mô hình UVR-MDX-NET-Voc_FT (tải ~65 MB từ TRvlvr/model_repo, kiểm SHA-256) chạy bằng onnxruntime, STFT viết lại bằng numpy (không cần torch), xử lý từng 2 phút. Lần đầu cài `onnxruntime-gpu==1.26.0` (bản cuối dùng CUDA 12, khớp torch cu128) với ràng buộc `pip freeze` để không đổi phiên bản thư viện đang có; không được thì `onnxruntime` CPU; thiếu CUDA thì tự chạy CPU (~bằng độ dài phim). Kết quả đệm trong `<thư mục phim>\tach_giong` (làm lại khi đổi phim). Trộn: nhạc nền giữ nguyên, chỉ giọng gốc bị hạ (sidechain ratio 20). Tách / trộn lỗi → tự dùng cách trộn cũ và ghi chú trong thông báo. Đã thử trong sandbox: giọng CD + nhạc tổng hợp, tách được giọng 26 dB / nhạc 30 dB; bộ lọc trộn: giọng gốc còn ×0,3 khi thuyết minh nói, nhạc ×1,0. Chưa thử GPU trên Windows.
- Sửa: `gioi_tinh_giong.py` (0.6.18) chưa được nhúng vào exe nên bản tự cập nhật thiếu script → nay nhúng cùng `tach_giong.py`.

## v0.6.21 (bộ chữ tiếng Việt cho game)
- Người dùng hỏi đưa bộ chữ Việt vẽ sẵn vào app. Menu Việt hóa > **Bộ chữ tiếng Việt** (`trang_bo_chu.rs`, lõi `bo_chu_viet.rs`): tải gói khi cần, chọn bộ theo loại (bitmap / phụ đề viền / SDF / mẫu ghép dấu), xem thử, "Xuất ra thư mục..." (chép bộ chữ + `HUONG_DAN.txt` ngắn theo loại game + giấy phép OFL + `HUONG_DAN_DAY_DU.md`), xuất font TTF gốc, và 4 công cụ chạy script bằng Python riêng: ghép dấu vào TTF game (`ghep_ttf.py`), ghép dấu vào atlas BMFont/JSON game (`ghep_dau_bmfont.py`), vẽ bộ chữ mới (`tao_bo_chu.py`, có viền / SDF), đổi sang Unity TMP (`xuat_tmp.py`). Lần đầu tự `pip install pillow fonttools numpy scipy` với ràng buộc `pip freeze`. KHÔNG cài thẳng vào game nào.
- Gói `assets/bo_chu_viet/bo-chu-viet.zip` (8,2 MB; 24 bộ, 13 font OFL, 6 script) KHÔNG nhúng vào exe: workflow phát hành đính kèm vào mỗi bản `v<phiên bản>`, app tải đúng bản của mình, kiểm kích thước + SHA-256 (`bo-chu-viet.zip.sha256`, có test so với file trong repo) rồi giải nén vào `du_lieu\bo_chu_viet`. Bản chạy thử từ PR (chưa phát hành) thì dùng "Nạp từ file zip...". Đổi gói → thay zip + file .sha256 + `GOI_KICH`.
- Đã thử trong sandbox Linux: giải nén gói thật, liệt kê 24 bộ, xuất, chạy thật cả 4 script qua `bo_chu_viet::chay`. Chưa thử trên Windows: bấm nút, hộp thoại chọn thư mục, tải từ GitHub, pip trên Python nhúng; chưa thử bộ chữ trong game thật nào.

## v0.6.22 (cắt ghép video)
- Người dùng nhờ thêm chức năng cắt ghép video. Trang "Xuất và ghép video" đổi thành **Cắt và ghép video** (menu Video), `video_studio.rs`:
  - Danh sách đoạn: mỗi dòng = file + ô **Từ** / **Đến** (trống = từ đầu / tới cuối; nhận `75`, `1:15`, `00:01:15.5`, dấu phẩy thập phân, `doc_moc`; sai thì báo đỏ ngay dòng đó). Nút "Tách thêm đoạn" tạo dòng mới cùng video bắt đầu ở mốc cuối dòng trên → lấy nhiều đoạn của một video. Lên / xuống / xóa / xóa hết.
  - Liên kết trình phát: "Thêm video đang phát"; khi đúng video đó đang mở thì cạnh ô Từ / Đến có nút "Lấy mốc" = vị trí đang phát (`Preview::trang_thai().pos`).
  - "Ghép thành một video" (≥2 dòng) và "Xuất từng đoạn ra thư mục..." (mỗi đoạn `<tên>_doan<N>.mp4/mkv`, không ghi đè, hủy giữa chừng thì xóa file dở).
  - Cách cắt: giữ nguyên codec → `-ss/-t` trước `-i`, ghép bằng ffconcat `inpoint/outpoint` (nhanh, lệch theo khung khóa, có ghi chú trên trang). Nén lại (H.264/H.265) mà có cắt → ghép bằng bộ lọc concat để cắt đúng khung (các video phải cùng kích thước, khác thì bật "Chuẩn hóa"). Lỗi thì xóa file ra dở.
- Đã thử trong sandbox bằng FFmpeg thật đúng các lệnh app dựng: cắt copy 5 s → 6,3 s (khung khóa), cắt nén lại 5,000 s; ghép copy 2 đoạn ~14,1 s; ghép bộ lọc 14,0 s; chuẩn hóa 640x360 + 1280x720 → 1920x1080 9,0 s. Test `doc_moc` / `ghi_moc` / `Doan::kiem`.
- Chưa thử trên Windows: bấm nút, hộp thoại chọn file / thư mục, nút "Lấy mốc" với trình phát mpv thật, NVENC.

## v0.6.23 (sao lưu / chuyển máy)
- Người dùng muốn lưu kết quả Việt hóa đã làm để sang máy khác chỉ cần cài vào game, không chạy lại từ đầu. Thẻ mới **SAO LƯU VIỆT HÓA** trong Cài đặt (menu Việt hóa → "Sao lưu / chuyển máy" cũng tới đây). Lõi `viet_hoa/sao_luu.rs` (không gọi API Windows, có test), giao diện `trang_sao_luu.rs`.
- **Xuất gói sao lưu...** → một file .zip, chọn mục (hiện số file + dung lượng từng mục):
  - Bản dịch: `du_lieu\viet_hoa_game\**` (bộ nhớ dịch, mục lục, `cau_hinh.json` game thêm tay, `do_file\*`) + `kho_kien_thuc.json`, `phien_am.json`. Bỏ `do_file\*\sao_luu\` và `da_ghi.json` (bản gốc / trạng thái cài của máy cũ). Không mang mã API.
  - Giọng riêng: `kho_giong()` (`giong_rieng`, `phan_bo.json`).
  - Lồng tiếng đã xong: Desktop `LongTieng_*.zip` (CD/DMM), `DichGame_LongTieng\RotTR|TR2013\mp3` + `ban_mau.txt`, `Chung\*\LongTieng`.
  - (tắt sẵn) File lồng dở CD `A|B\_wem*` để lồng tiếp – rất nặng.
  - json/txt nén deflate, âm thanh / zip để nguyên (stored), file ≥4 GB dùng zip64. Kê khai `sao_luu.json`: bản app, mục, số file, md5 `0020\0.pamt` của Crimson Desert.
- **Nhập gói sao lưu...**: đọc kê khai, cảnh báo nếu gói từ app mới hơn hoặc Crimson Desert khác bản (bản dịch vẫn dùng được vì tra theo câu tiếng Anh; câu mới hiện ở số "còn"), bấm "Nhập vào máy này". File giống hệt bỏ qua; file khác thì giữ bản cũ thành `*.truoc_nhap`. Lồng tiếng / giọng riêng ghi vào `DichGame_LongTieng` đang có, chưa có thì ổ game CD/TR, không có game thì ổ Windows. Gói DMM ra Desktop.
- `do_file\<tên>_<md5 đường dẫn game>`: md5 đổi khi game nằm chỗ khác → thư mục nhập mang dấu `.tu_may_khac`; `thu_muc_viec` tự đổi tên đúng một thư mục cùng tên game có dấu đó.
- Đã thử: test `xuat_nhap_chuyen_may`, `dung_thi_xoa_file_do`, `khong_phai_goi_sao_luu` (chạy trên Linux với zip 9.8.2 thật); clippy cho Windows không thêm cảnh báo.
- Chưa thử trên Windows: bấm nút, hộp thoại lưu / chọn file, gói lồng tiếng hàng chục GB, nhập rồi Cài vào game thật.

## v0.6.24 (game Unity: BepInEx + XUnity.AutoTranslator)
- Người dùng chọn làm hỗ trợ game Unity (báo cáo tìm repo nhiều engine, mục 1). Menu Việt hóa > **Game Unity** (`trang_unity.rs`, lõi `viet_hoa/unity.rs`), module riêng, không đụng `trang_viet_hoa.rs`.
- **Nhận diện** (`nhan_dien`): thư mục có `<tên>.exe` + `<tên>_Data`; IL2CPP = `GameAssembly.dll` / `il2cpp_data`, Mono = `Managed\Assembly-CSharp.dll`…; 32/64-bit đọc PE header; phiên bản Unity đọc từ đầu `globalgamemanagers` / `data.unity3d`. Nhận ra BepInEx 5 / BepInEx 6 IL2CPP / MelonLoader có sẵn, thư mục EasyAntiCheat / BattlEye (có thì KHÔNG cài).
- **Cài** (`cai`): Mono → BepInEx 5.4.23.6, IL2CPP → BepInEx 6.0.0-pre.2 (bản IL2CPP duy nhất trên GitHub; builds.bepinex.dev bị chặn từ sandbox nên không ghim được bản BE); XUnity.AutoTranslator 5.6.3.1 đúng gói Mono / IL2CPP. Tải về `cong_cu\unity`, ghim kích thước + SHA-256. Unity 2023+ / Unity 6 IL2CPP: nút "Cài bằng zip BepInEx khác..." (app kiểm zip có `winhttp.dll` + `BepInEx.Unity.IL2CPP.dll`). Game có sẵn BepInEx đúng loại thì chỉ thêm XUnity.
- **Sao lưu / Gỡ**: `du_lieu\viet_hoa_game\unity\<tên>_<md5>\cai_dat.json` ghi file app tạo, thư mục cao nhất app tạo (vd `BepInEx`, `dotnet`) và file bị ghi đè (bản gốc ở `sao_luu\`). Lỗi giữa chừng vẫn lưu sổ để Gỡ. Gỡ: xóa đúng những thứ đó, trả file gốc, chép `_AutoGeneratedTranslations.txt` vào dữ liệu app trước.
- **Cấu hình** `BepInEx\config\AutoTranslatorConfig.ini` (viết sẵn trước lần chạy đầu để XUnity KHÔNG gửi chữ lên Google): Language=vi, FromLanguage=en, Endpoint=CustomTranslate (hoặc rỗng nếu tắt "Dịch trực tiếp"), `[Custom] Url=http://127.0.0.1:47391/dich`, OverrideFont (UGUI) và FallbackFontTextMeshPro = tên font Windows (Arial…; XUnity 5.6.3.1 tự tạo font TMP từ font hệ thống, không cần asset bundle).
- **Máy dịch tại chỗ** (`bat_may_chu`): HTTP nhỏ trên 127.0.0.1:47391 cho XUnity: bộ nhớ dịch của game → `dich::tim_da_luu` → offline (nếu có) → trả nguyên văn; câu mới ghi `chu_goc.txt`. Dịch kỹ bằng `ViecDich` (Claude / offline) trên chữ đã thu + `_AutoGeneratedTranslations.txt`, "Ghi bản dịch vào game" → `BepInEx\Translation\vi\Text\VietHoa.txt` (ưu tiên hơn file tự sinh). Mã hóa dòng giống `TextHelper` của XUnity (`\=`, `\n`, `\\`); câu có `//` bị bỏ vì XUnity coi là chú thích.
- Đã thử trong sandbox Linux (lõi `unity.rs` biên dịch riêng với module giả): 9 test + cài / gỡ bằng 4 gói zip THẬT (BepInEx 5 x64, BepInEx 6 IL2CPP x64, XUnity Mono / IL2CPP) vào game giả → gỡ xong thư mục giống hệt ban đầu; máy dịch tại chỗ trả đúng qua TCP. `cargo check` / `clippy` cho Windows sạch.
- Chưa thử trên Windows / game thật: bấm nút, tải từ GitHub, BepInEx nạp được không, XUnity gọi máy dịch tại chỗ, font Arial trong TMP, phím Alt+R nạp lại.

## v0.6.25 (Việt hóa game RPG Maker MV/MZ và Ren'Py)
- Người dùng chọn làm mục 3 trong báo cáo `state/tim-repo-nhieu-game/bao_cao.md`. Viết thẳng bằng Rust, không chép mã GPL/AGPL (chỉ đọc mã Ren'Py MIT để biết định dạng).
- Thư viện game tự nhận ra engine (`trang_viet_hoa/engine.rs`, nhớ kết quả theo thư mục) → nút "Việt hóa RPG Maker MV/MZ" hoặc "Việt hóa Ren'Py". Thẻ game giống Tomb Raider: dịch offline / Claude / AI local sửa, cài (kèm font Be Vietnam Pro, có thể bỏ), gỡ.
- `sao_luu_goc.rs` (dùng chung): `<game>\_viet_hoa_goc\viet_hoa.json` ghi file đã thay (bản gốc chép vào đây), file / thư mục app tạo; danh sách ghi TRƯỚC khi ghi file. Gỡ = trả bản gốc, xóa file / thư mục app tạo (kể cả `.rpyc` Ren'Py tự sinh). Luôn trích chữ từ bản gốc nên cài lại nhiều lần không hỏng.
- RPG Maker (`rpg_maker.rs`): `data/*.json` (MV: `www/data`). Lấy tên / mô tả CSDL, System (terms, kiểu), Map (displayName + sự kiện), CommonEvents, Troops: lệnh 401 gộp cả khung thành một câu → dịch → ngắt dòng lại (44 ký tự có mặt, 56 không mặt; thêm lệnh 401, khung tự sang trang), 405, 102/402, 324/325. Giữ tên nhân vật. Mã `\C[2]` `\N[1]` `\.` `\{`… đổi thành thẻ `{\C[2]}` để máy dịch giữ. Font: MV ghi `fonts/gamefont.css`, MZ đổi `System.json > advanced.mainFontFilename`.
- Ren'Py (`renpy.rs`): chạy python của chính game (`lib\py3-windows-x86_64\python.exe <Game>.py <thư mục> viet_hoa_trich ...`) với lệnh tạm đăng ký trong `game\zz_viet_hoa_trich.rpy` (xóa ngay sau) → engine tự đọc .rpy/.rpyc/.rpa, xuất mọi khối dịch (id do Ren'Py tính, mã câu lệnh `get_code` với chữ thay bằng `VHMARK<n>Z`) + chuỗi (scanstrings + menu từ AST) ra `du_lieu\viet_hoa_game\renpy_<thư mục>\trich.json`. Cài: `game\tl\viethoa\viet_hoa.rpy` (translate … + strings), font + `viet_hoa_font.rpy` (đổi mọi `gui.*_font`, style default), `game\zz_viet_hoa.rpy` đặt `config.language = "viethoa"`. Biến `[name]` đổi thành thẻ `{[name]}` khi dịch.
- Đã thử trong sandbox Linux (crate tạm với stub): test mã hóa / ngắt dòng / gộp lời thoại, game MZ mẫu trích → cài → đọc lại vẫn ra tiếng Anh → cài lần 2 → gỡ trả đúng bản gốc; Ren'Py: định dạng tl, cài / gỡ trên thư mục giả. Chưa chạy engine Ren'Py thật (sandbox không cho chạy file thực thi tải về). Chưa thử trên Windows / game thật nào; chữ thoại dài / font có thể cần chỉnh độ rộng dòng.
- Chưa làm: RPG Maker XP/VX/Ace (Ruby Marshal), Wolf RPG, chữ trong plugin (`js/plugins.js`), game MV/MZ đóng gói một exe; Ren'Py: chữ trong screen của game chỉ có .rpyc (không có .rpy) và font đặt cứng trong style riêng.

## v0.6.26 (tăng / giảm âm lượng tiếng lồng)
- Người dùng: tiếng lồng game và phim nhiều khi khá nhỏ. Module mới `am_luong.rs`: thanh trượt −12…+18 dB (bước 1 dB, hiện kèm %), nút "Mặc định" và "▶ Nghe thử" (phát câu VieNeu mới nhất trong thư mục `wav` của chỗ đó với mức đang chọn, cắt 12 s). Mức lưu ở `du_lieu\am_luong_long_tieng_game.txt` / `am_luong_thuyet_minh_phim.txt` (qua `cau_hinh::luu_khoa`).
- Tăng trên 100% không vỡ tiếng: trong app dùng `am_luong::tang` (nhân rồi giới hạn mềm tanh trên 0,85, `wwise::chuan_hoa` gọi lại hàm này); qua ffmpeg dùng `volume=XdB,alimiter=limit=0.95:level=0` (level=0 để alimiter không tự chuẩn hóa).
- Game: Tomb Raider `4 + X` dB (đã có tanh trong `long_tieng_tr.py`), Crimson Desert `6 + X` dB (thư mục `_wem_<dB>db` nên đổi mức thì Wwise mã hóa lại, không đọc lại), trang Lồng tiếng chung (`long_tieng_chung::long_tieng` thêm `tang_db`; `am_luong_da_dung.txt` trong thư mục làm việc: đổi mức thì mã hóa lại mọi file rồi bấm Cài lại). Làm tự động (`tu_dong.rs`) dùng cùng mức đã lưu.
- Phim (thuyết minh): `Tuy.tang_db`; `loc_tron` chỉ tăng nhánh giọng thuyết minh (nhánh sidechain giữ nguyên nên mức hạ tiếng gốc không đổi) rồi `alimiter` cả bản trộn; file `_thuyetminh_giong.m4a` cũng được tăng. "Chỉ làm thử 10 dòng đầu" dùng cùng mức. Các câu đã đọc có trong bộ nhớ nên làm lại chỉ trộn lại.
- Đã thử trong sandbox Linux: `cargo check` / `clippy` cho Windows sạch (không cảnh báo mới), 3 test `am_luong` chạy trong crate tạm, hai bộ lọc trộn (cách cũ + tách giọng) chạy thật bằng ffmpeg; sóng sin gần 0 dBFS + 12 dB: không alimiter 76.000 mẫu bị cắt, có alimiter đỉnh −0,4 dB.
- Chưa thử trên Windows: kéo thanh trượt, nút Nghe thử (phát qua MCI), lồng thật TR / CD / game chung và tạo thuyết minh với mức ≠ 0.

## v0.6.27 (sửa thiếu script khi exe nằm trong thư mục có mã nguồn)
- Người dùng: chia người nói báo "thiếu D:\Việt hóa\scripts\gioi_tinh_giong.py – chỉ dùng cao độ". Nguyên nhân: `D:\Việt hóa` là bản checkout mã nguồn cũ (có `Cargo.toml`), nên `goc()` coi đó là chạy từ mã nguồn và `chep_script_nhung` bỏ qua, không chép script nhúng ra `scripts\`. Bản tự cập nhật vì vậy thiếu `gioi_tinh_giong.py`, `tach_giong.py` và giữ script cũ.
- Sửa: chỉ bỏ qua khi exe nằm trong thư mục `target\` (do cargo build) **và** có `Cargo.toml`; còn lại luôn chép (ghi đè file khác nội dung).

## v0.6.28 (sửa văng app khi bấm vào Video)
- Người dùng: bấm mục Video là app tắt ngay. Windows Event Log: `ucrtbase.dll`, mã `0xc0000409` (FAST_FAIL 7 = `abort()` của mã C), không có dòng "LỖI NẶNG" trong nhật ký (không phải panic Rust).
- Nguyên nhân: `Preview::ve_cai_dat` (vẽ mỗi khung hình ở trang Video) gọi `Api::load()` để biết đã có thư viện video chưa → mỗi khung hình nạp rồi `FreeLibrary` libmpv-2.dll cùng các DLL phụ thuộc; khi gỡ DLL có lúc tự abort.
- Sửa: `Api::co_san()` nạp một lần, nạp được thì giữ DLL suốt đời app (`mem::forget`), các lần sau chỉ đọc cờ. Đóng trình phát cũng không còn gỡ libmpv khỏi bộ nhớ.

## v0.6.29 — Nút ẩn/xóa từng video, Train giọng LoRA & sửa lỗi
- **Thư viện phim (`thu_vien_phim.rs`)**:
  - Thêm nút **✕** khi rê chuột vào từng ô video (bỏ khỏi gần đây ở Trang chủ, ẩn khỏi thư viện ở Thư viện video/nhạc, không xóa file gốc trên ổ đĩa) + menu chuột phải "Ẩn khỏi thư viện" + nút "Hiện lại N file đã ẩn" + nút "Xóa hết gần đây".
  - Lọc đuôi file video/nhạc cho nút "Thêm file..." trong Danh sách phát; đồng bộ thanh âm lượng mini-bar tối đa 200%.
- **Train giọng LoRA (`train_giong.rs`, `trang_train_giong.rs`, `scripts/train_giong.py`)**:
  - Thêm mục **Lồng tiếng → Train giọng**: gửi 1 hoặc nhiều video/audio dài → tự tách tiếng & chép lời Whisper → cắt clip 3–14 giây → cho xem/sửa/xóa clip → train LoRA trên VieNeu-TTS v3 Turbo (tự tải script `finetune/` và cài `peft`/`accelerate`/`pyarrow` theo `pip freeze`) → nghe thử trực tiếp.
  - Tích hợp giọng đã train vào dropdown chọn giọng của **Thuyết minh phim** (`thuyet_minh.rs`, `scripts/thuyet_minh.py`, `trang_phu_de_phim.rs`).
- **Sửa lỗi & tối ưu**:
  - Sửa nút "+ Clone giọng mới" ở cột phải trỏ nhầm tab Giọng mẫu → Clone giọng (`giao_dien.rs`).
  - Dùng `video_studio::tim_ffmpeg()` thay vì đường dẫn cứng và sửa `bo_the` không nuốt câu khi thiếu dấu đóng `<`/`{` (`phu_de_phim.rs`).
  - Thêm luồng canh hủy cho VieNeu để bấm Dừng ngắt tiến trình con ngay kể cả khi stdout đang chờ (`giong_vieneu.rs`).
  - Khởi tạo WinRT (`RoInitialize`) trong `Ocr::moi()` cho các luồng quét vùng (`ocr.rs`).
  - Dùng tên file tạm theo timestamp trong `xoa_phu_de.rs`; cache regex `[A-Za-z]{2,}` bằng `OnceLock` trong `viec_dich.rs`.
