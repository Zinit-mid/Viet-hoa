//! Đọc bảng chữ `StringTable` trực tiếp từ file `.uexp` / `.uasset` của Unreal Engine 4/5.
//!
//! Nhiều game Unreal không đưa toàn bộ chữ vào `Game.locres` mà lưu trong các asset `StringTable`
//! (`TableNamespace: FString`, `Count: i32`, sau đó là `Count` cặp `(Key: FString, SourceString: FString)`).

/// Đọc một `FString` chuẩn Unreal (độ dài `i32` LE: dương = ASCII/UTF-8 kèm `\0`, âm = UTF-16LE kèm `\0`).
fn doc_fstring(b: &[u8], pos: &mut usize) -> Option<String> {
    if *pos + 4 > b.len() {
        return None;
    }
    let len = i32::from_le_bytes(b[*pos..*pos + 4].try_into().ok()?);
    *pos += 4;
    if len == 0 {
        return Some(String::new());
    }
    if len > 0 {
        let n = len as usize;
        if n > 65_536 || *pos + n > b.len() {
            return None;
        }
        let slice = &b[*pos..*pos + n];
        if *slice.last()? != 0 {
            return None;
        }
        let s = std::str::from_utf8(&slice[..n - 1]).ok()?;
        *pos += n;
        Some(s.to_string())
    } else {
        let n_u16 = (-len) as usize;
        if n_u16 > 32_768 || *pos + n_u16 * 2 > b.len() {
            return None;
        }
        let mut units = Vec::with_capacity(n_u16);
        for chunk in b[*pos..*pos + n_u16 * 2].chunks_exact(2) {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        if *units.last()? != 0 {
            return None;
        }
        let s = String::from_utf16(&units[..n_u16 - 1]).ok()?;
        *pos += n_u16 * 2;
        Some(s)
    }
}

fn hop_le_khoa_st(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= 128
        && k.bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'<' | b'>'))
}

fn hop_le_chu_st(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 8192
        && !v.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

/// Quét và trích các cặp `(Key, SourceString)` từ dữ liệu nhị phân `.uexp`/`.uasset` của `UStringTable`.
/// Trả về `(TableNamespace, Vec<(Key, SourceString)>)` nếu tìm thấy bảng hợp lệ.
pub fn doc_string_table(data: &[u8]) -> Option<(String, Vec<(String, String)>)> {
    if data.len() < 16 {
        return None;
    }
    let mut tot_nhat: Option<(String, Vec<(String, String)>)> = None;

    for start in 0..data.len().saturating_sub(16) {
        let ns_len = i32::from_le_bytes(data[start..start + 4].try_into().ok()?);
        if !(2..=128).contains(&ns_len) {
            continue;
        }
        let mut pos = start;
        let Some(ns) = doc_fstring(data, &mut pos) else {
            continue;
        };
        if !hop_le_khoa_st(&ns) {
            continue;
        }
        if pos + 4 > data.len() {
            continue;
        }
        let count = i32::from_le_bytes(data[pos..pos + 4].try_into().ok()?);
        if !(1..=50_000).contains(&count) {
            continue;
        }
        pos += 4;
        let mut cap = Vec::with_capacity((count as usize).min(256));
        let mut ok = true;
        for _ in 0..count {
            let Some(k) = doc_fstring(data, &mut pos) else {
                ok = false;
                break;
            };
            let Some(v) = doc_fstring(data, &mut pos) else {
                ok = false;
                break;
            };
            if !hop_le_khoa_st(&k) || !hop_le_chu_st(&v) {
                ok = false;
                break;
            }
            cap.push((k, v));
        }
        if ok && !cap.is_empty() {
            let hon = tot_nhat
                .as_ref()
                .map(|(_, cu)| cap.len() > cu.len())
                .unwrap_or(true);
            if hon {
                tot_nhat = Some((ns, cap));
            }
        }
    }
    tot_nhat
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ghi_fstring(out: &mut Vec<u8>, s: &str) {
        if s.is_ascii() {
            out.extend_from_slice(&((s.len() + 1) as i32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
            out.push(0);
        } else {
            let u: Vec<u16> = s.encode_utf16().collect();
            out.extend_from_slice(&(-((u.len() + 1) as i32)).to_le_bytes());
            for c in u {
                out.extend_from_slice(&c.to_le_bytes());
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }

    #[test]
    fn doc_duoc_string_table_ascii_va_utf16() {
        let mut buf = vec![0u8; 12]; // header giả
        ghi_fstring(&mut buf, "UI_Menu");
        buf.extend_from_slice(&2i32.to_le_bytes());
        ghi_fstring(&mut buf, "Btn_Play");
        ghi_fstring(&mut buf, "Start Game");
        ghi_fstring(&mut buf, "Btn_Exit");
        ghi_fstring(&mut buf, "Thoát trò chơi");

        let (ns, cap) = doc_string_table(&buf).expect("phải đọc được StringTable");
        assert_eq!(ns, "UI_Menu");
        assert_eq!(cap.len(), 2);
        assert_eq!(cap[0], ("Btn_Play".into(), "Start Game".into()));
        assert_eq!(cap[1], ("Btn_Exit".into(), "Thoát trò chơi".into()));
    }
}
