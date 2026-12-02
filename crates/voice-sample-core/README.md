# Voice Sample Core

Thư viện Rust xử lý mẫu giọng mono cho việc clone giọng. Cần FFmpeg trên PATH hoặc một đường dẫn trong `Config::ffmpeg_path`. Feature `preview` bật mặc định, dùng WinMM trên Windows và Rodio/CPAL trên các hệ điều hành còn lại. Trên Linux, khi build feature này cần thư viện phát triển ALSA và `pkg-config`.

## Dùng trong một ứng dụng Rust

```toml
[dependencies]
voice-sample-core = { path = "crates/voice-sample-core" }
# Chỉ trích xuất và xử lý theo lô:
# voice-sample-core = { path = "crates/voice-sample-core", default-features = false }
```

```rust
use voice_sample_core::{extract_best_voice_sample, Config};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config { voice_filter: true, ..Config::default() };
    let sample = extract_best_voice_sample("phim.mkv", "mau.wav", &config)?;
    println!("{:.3} s, {:.3} s, {:.1}/100",
        sample.start_sec, sample.duration_sec, sample.quality_score);
    Ok(())
}
```

- Mặc định dùng WAV PCM signed 16-bit, mono, 24 kHz, bước 250 ms. `sample_rate` nhận 8–96 kHz. Bước nhận từ 10 ms đến 8 giây và làm tròn theo mẫu.
- Bộ giải mã quét luồng âm thanh đầu tiên. Mốc bắt đầu tính từ mẫu đầu tiên của luồng đã giải mã. Cửa sổ cuối sát EOF cũng được chấm điểm. Đoạn ngắn giữ số mẫu hiện có sau đổi tần số.
- Bộ chấm điểm dùng khung xấp xỉ 40 ms, năng lượng dải giọng, số lần qua zero và độ đều của tín hiệu. Thứ hạng kết hợp phần có thoại, khoảng lặng dài nhất, RMS, biến động dB và tỷ lệ mẫu có trị tuyệt đối từ 0.99. Điểm 0–100 là điểm xếp hạng chất lượng. Nhạc, tiếng nền hoặc nhiều người nói cùng lúc có thể khiến bộ dò nhầm.
- Bật `voice_filter` để lọc high-pass 80 Hz và low-pass 8 kHz. Ở tần số mẫu thấp, low-pass hạ xuống 45% tần số mẫu. Đầu ra giữ mức âm lượng của tín hiệu đã chọn.
- FFmpeg truyền PCM qua pipe. Bộ quét giữ cửa sổ hiện tại cùng đoạn tốt nhất trong RAM. Hãy tạo thư mục đầu ra trước khi gọi. WAV cuối được ghi rồi đổi tên trong cùng thư mục, sau khi giải mã thành công.

## Xử lý lô

Gọi `extract_batch(&jobs, &config, |progress| { /* gửi sự kiện */ })` với các `BatchJob` chứa `input_path` và `output_path`. Kết quả theo thứ tự đầu vào, kể cả khi có tệp lỗi. Callback nhận một sự kiện cho mỗi tệp hoàn tất, trên luồng xử lý. `max_parallel_jobs` giới hạn số FFmpeg chạy đồng thời. Gọi hai API trích xuất từ tác vụ nền nếu ứng dụng có UI.

## Nghe thử

```rust
use voice_sample_core::preview::{PlaybackEvent, PreviewPlayer};

fn nghe_thu() -> Result<PreviewPlayer, Box<dyn std::error::Error>> {
    let player = PreviewPlayer::new()?;
    player.load_wav("mau.wav")?;
    player.play(Some(0.5))?;
    Ok(player)
}

fn cap_nhat(player: &PreviewPlayer) {
    let state = player.snapshot();
    println!("{:?} {:.2}/{:.2}", state.state, state.position_sec, state.duration_sec);
    while let Some(event) = player.try_event() {
        match event {
            PlaybackEvent::Loaded { clip_id, .. } => println!("Đã nạp mẫu {clip_id}"),
            PlaybackEvent::Finished { clip_id } => println!("Đã phát xong mẫu {clip_id}"),
            PlaybackEvent::Error { error, .. } => eprintln!("{error}"),
        }
    }
}
```

Giữ `PreviewPlayer` trong trạng thái của ứng dụng. Dùng `pause()`, `resume()`, `stop()` và `seek(giay)`. `play(None)` phát từ đầu. `seek()` khi đang tạm dừng giữ trạng thái tạm dừng. Nạp tệp mới tự dừng đoạn trước. `load_pcm(rate, Arc<[f32]>)` nhận buffer mono trong khoảng -1 đến 1. Preview giới hạn 60 giây. Lỗi đọc tệp và lỗi thiết bị đến qua `PlaybackEvent::Error`, còn lỗi hàng đợi trả trực tiếp từ hàm gọi.

Chạy phép kiểm tra qua thiết bị âm thanh mặc định trên máy có loa hoặc tai nghe:

```powershell
cargo run -p voice-sample-core --locked --example preview_smoke
cargo run -p voice-sample-core --locked --example preview_smoke -- "mau.wav"
```

Lệnh đầu phát vài âm kiểm tra ngắn. Lệnh thứ hai dùng WAV PCM16 mono vừa xuất, dài từ 1,5 giây. Chương trình đợi thiết bị kéo dữ liệu, kiểm tra vị trí phát, tạm dừng, tua, tiếp tục, dừng, `Finished` và thay mẫu trong lúc phát.

## Điểm nối vào Việt Hóa

`viet_hoa::clone_giong::mau_tu_dong` chọn FFmpeg trong `cong_cu/ffmpeg/bin` trước rồi dùng PATH. Mẫu tự động dùng 48 kHz để tương thích với `clone_giong::nghe_thu` và `clone_giong::luu`. Gọi `chuan_bi` hoặc `chuan_bi_hang_loat` để tạo WAV, `nap_nghe_thu` để nghe mẫu gốc đã xử lý và `doc_mau` để đọc buffer cho VieNeu. Luồng cắt theo mốc người dùng nằm trong `clone_giong::chuan_bi_doan`.

```powershell
$env:VOICE_SAMPLE_REQUIRE_FFMPEG = "1"
cargo test -p voice-sample-core --locked
```
