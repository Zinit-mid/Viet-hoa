# Giấy phép mã nguồn bên thứ ba

Các phần dưới đây được chuyển / dựa theo mã nguồn mở. Thông báo bản quyền và giấy phép được giữ nguyên theo yêu cầu của giấy phép.

| Phần trong app | Nguồn | Giấy phép |
|---|---|---|
| `src/viet_hoa/wem_giai_ma.rs` (cách giải mã .wem: ww2ogg, thử bộ mã mặc định rồi aoTuV, kiểm hợp lệ) | [coconutbird/wemkit](https://github.com/coconutbird/wemkit) @ 5bd73e1 – Copyright (c) 2026 coconutbird | MIT |
| Thư viện `ww2ogg` 0.1.0 (crate) | [coconutbird/ww2ogg-rs](https://github.com/coconutbird/ww2ogg-rs) | BSD-3-Clause |
| Thư viện `lewton` 0.10 (crate) | [RustAudio/lewton](https://github.com/RustAudio/lewton) | MIT hoặc Apache-2.0 |
| `cd_giong::gioi_theo_ten` (mã giới tính trong tên giọng dân thường nhm/nhw/…) | [hzeemr/crimsonforge](https://github.com/hzeemr/crimsonforge) `core/audio_index.py` – Copyright (c) 2026 hzeem | MIT |
| `crimson_desert::so_danh_muc` (so danh mục chữ cũ / mới khi game cập nhật) | [user18956325/crimson-desert-localization-builder-public](https://github.com/user18956325/crimson-desert-localization-builder-public) @ 64c1577 – Copyright (c) 2026 Zero_hacker | MIT |
| `scripts/tach_giong.py` (cách chạy mô hình MDX-Net: STFT, chia đoạn, chồng 25 %, bù) | [nomadkaraoke/python-audio-separator](https://github.com/nomadkaraoke/python-audio-separator) @ 3f93d6c – Copyright (c) 2023 karaokenerds | MIT |
| `viet_hoa::unity::ma_hoa` / `doc_dong` (đọc / ghi dòng `gốc=dịch` theo `TextHelper` của XUnity) | [bbepis/XUnity.AutoTranslator](https://github.com/bbepis/XUnity.AutoTranslator) @ bf294dc – Copyright (c) 2018 Bepis | MIT |
| Mô hình `UVR-MDX-NET-Voc_FT.onnx` (tải khi dùng, không nằm trong app) | [TRvlvr/model_repo](https://github.com/TRvlvr/model_repo) (Ultimate Vocal Remover) | theo kho mô hình UVR |

Gói tải về khi người dùng bấm Cài trong trang Game Unity (không nhúng vào app, tải từ GitHub chính chủ, kiểm SHA-256): BepInEx 5.4.23.6 / 6.0.0-pre.2 ([BepInEx/BepInEx](https://github.com/BepInEx/BepInEx), LGPL-2.1, chép nguyên bản không sửa) và XUnity.AutoTranslator 5.6.3.1 (MIT).

## Văn bản giấy phép MIT (áp dụng cho từng bản quyền ở trên)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Ren'Py / RPG Maker (v0.6.25)
- Không chép mã. Chỉ đọc mã Ren'Py (MIT, renpy/renpy) để làm đúng định dạng `translate` / `strings` và lệnh dòng lệnh; script trích chữ chạy bằng engine có sẵn trong game người dùng.
- Font Be Vietnam Pro (SIL OFL 1.1) chép vào game khi cài, kèm `OFL_BeVietnamPro.txt`.
