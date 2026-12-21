//! API chuẩn OpenAI (`/chat/completions`): dùng chung cho Gemini, DeepSeek, OpenRouter, Groq, LM Studio...
//!
//! Cấu hình lưu trong `du_lieu/`:
//!   - `openai_url.txt`   : Base URL (vd `https://generativelanguage.googleapis.com/v1beta/openai`)
//!   - `openai_model.txt` : Tên model (vd `gemini-2.5-flash`, `deepseek-chat`)
//!   - `khoa_openai.txt`  : API key (có thể để trống nếu gọi máy chủ cục bộ `127.0.0.1` / `localhost`)

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{bail, Result};

use super::claude::LoiDung;
use crate::cau_hinh;

pub const FILE_KHOA: &str = "khoa_openai.txt";
pub const FILE_URL: &str = "openai_url.txt";
pub const FILE_MODEL: &str = "openai_model.txt";

pub const URL_MAC_DINH: &str = "https://api.openai.com/v1";
pub const MODEL_MAC_DINH: &str = "gpt-4o-mini";

/// Các mẫu có sẵn (tên, base_url, model gợi ý).
pub const MAU: &[(&str, &str, &str)] = &[
    (
        "Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "gemini-2.5-flash",
    ),
    ("DeepSeek", "https://api.deepseek.com/v1", "deepseek-chat"),
    (
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "google/gemini-2.5-flash",
    ),
    ("LM Studio", "http://127.0.0.1:1234/v1", "local-model"),
];

pub static KHOA_HONG: AtomicBool = AtomicBool::new(false);

pub fn url() -> String {
    cau_hinh::doc_khoa(FILE_URL).unwrap_or_else(|| URL_MAC_DINH.to_string())
}

pub fn model() -> String {
    cau_hinh::doc_khoa(FILE_MODEL).unwrap_or_else(|| MODEL_MAC_DINH.to_string())
}

fn la_cuc_bo(u: &str) -> bool {
    let t = u.to_ascii_lowercase();
    t.contains("127.0.0.1") || t.contains("localhost")
}

/// Đã cấu hình đủ để gọi API chuẩn OpenAI (có mã API, hoặc dùng máy chủ cục bộ).
pub fn co_cau_hinh() -> bool {
    if KHOA_HONG.load(Ordering::Relaxed) {
        return false;
    }
    if cau_hinh::doc_khoa(FILE_KHOA).is_some() {
        return true;
    }
    cau_hinh::doc_khoa(FILE_URL).is_some_and(|u| la_cuc_bo(&u))
}

pub fn nhan_nut() -> String {
    let m = model();
    let ngan: String = m.chars().take(24).collect();
    format!("Dịch API ({ngan})")
}

/// Gọi `/chat/completions`, tự thử lại khi gặp lỗi tạm (429/5xx).
/// Trả `(nội dung, input_tokens, output_tokens)`.
pub fn goi_day_du(he_thong: &str, noi_dung: &str, toi_da: u32) -> Result<(String, u64, u64)> {
    let base = url();
    let endpoint = format!("{}/chat/completions", base.trim_end_matches('/'));
    let khoa = cau_hinh::doc_khoa(FILE_KHOA);
    if khoa.is_none() && !la_cuc_bo(&base) {
        return Err(LoiDung(
            "chưa có mã API chuẩn OpenAI (Cài đặt > Mã API)".into(),
        )
        .into());
    }
    let than = serde_json::json!({
        "model": model(),
        "max_tokens": toi_da,
        "temperature": 0.2,
        "messages": [
            {"role": "system", "content": he_thong},
            {"role": "user", "content": noi_dung},
        ],
    });
    for lan in 0..6u64 {
        let mut req = ureq::post(&endpoint).timeout(Duration::from_secs(180));
        if let Some(k) = &khoa {
            req = req.set("Authorization", &format!("Bearer {k}"));
        }
        let tra: serde_json::Value = match req.send_json(than.clone()) {
            Ok(r) => r.into_json()?,
            Err(ureq::Error::Status(401 | 403, _)) => {
                KHOA_HONG.store(true, Ordering::Relaxed);
                return Err(LoiDung(
                    "mã API OpenAI-compatible không hợp lệ (HTTP 401/403) – kiểm tra lại trong Cài đặt"
                        .into(),
                )
                .into());
            }
            Err(ureq::Error::Status(429 | 500 | 502 | 503 | 529, _)) => {
                std::thread::sleep(Duration::from_secs(5 + lan * 10));
                continue;
            }
            Err(ureq::Error::Status(ma, r)) => {
                let tb = r.into_string().unwrap_or_default();
                let tb: String = serde_json::from_str::<serde_json::Value>(&tb)
                    .ok()
                    .and_then(|v| v["error"]["message"].as_str().map(String::from))
                    .unwrap_or_else(|| tb.chars().take(200).collect());
                let thap = tb.to_lowercase();
                if thap.contains("credit")
                    || thap.contains("billing")
                    || thap.contains("insufficient")
                    || thap.contains("quota")
                {
                    return Err(LoiDung(format!("tài khoản API hết hạn mức/tiền: {tb}")).into());
                }
                bail!("API lỗi HTTP {ma}: {tb}");
            }
            Err(_) => {
                std::thread::sleep(Duration::from_secs(2 + lan * 3));
                continue;
            }
        };
        let chu = tra["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        let vao = tra["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
        let ra = tra["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        return Ok((chu, vao, ra));
    }
    bail!("API bận hoặc mất mạng, đã thử lại nhiều lần")
}
