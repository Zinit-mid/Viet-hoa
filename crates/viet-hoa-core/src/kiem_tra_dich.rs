//! Kiểm tra chất lượng bản dịch (QA) trước khi đóng gói vào game.
//!
//! Phát hiện tự động các lỗi dễ gây vỡ giao diện hoặc văng game:
//! - Mất / lệch biến định dạng: `{0}`, `{Name}`, `%s`, `%d`, `%.1f`, `%1$s`
//! - Mất / lệch thẻ định dạng: `<color=...>`, `</color>`, `<b>`, `</b>`, `\n`
//! - Câu chưa dịch (giống hệt bản gốc tiếng Anh khi dài >= 3 từ)
//! - Bản dịch quá dài so với nhãn giao diện ngắn

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoaiLoi {
    LechBien,
    LechThe,
    ChuaDich,
    QuaDai,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoiDich {
    pub goc: String,
    pub dich: String,
    pub loai: LoaiLoi,
    pub chi_tiet: String,
}

#[derive(Debug, Clone, Default)]
pub struct BaoCaoQa {
    pub tong_da_dich: usize,
    pub lech_bien: usize,
    pub lech_the: usize,
    pub chua_dich: usize,
    pub qua_dai: usize,
    pub mau_loi: Vec<LoiDich>,
}

impl BaoCaoQa {
    pub fn tong_loi(&self) -> usize {
        self.lech_bien + self.lech_the + self.chua_dich + self.qua_dai
    }

    pub fn tom_tat(&self) -> String {
        if self.tong_loi() == 0 {
            return format!(
                "QA đạt chuẩn: đã kiểm {} câu dịch, không phát hiện lỗi biến/thẻ định dạng!",
                self.tong_da_dich
            );
        }
        let mut s = format!(
            "QA kiểm {} câu → phát hiện {} cảnh báo (lệch biến: {}, lệch thẻ: {}, chưa dịch: {}, quá dài: {}).",
            self.tong_da_dich,
            self.tong_loi(),
            self.lech_bien,
            self.lech_the,
            self.chua_dich,
            self.qua_dai
        );
        if !self.mau_loi.is_empty() {
            s.push_str("\nVí dụ:");
            for l in self.mau_loi.iter().take(5) {
                let g: String = l.goc.chars().take(45).collect();
                s.push_str(&format!("\n• [{}] \"{}\"", l.chi_tiet, g.replace('\n', "\\n")));
            }
        }
        s
    }
}

fn tach_bien(s: &str) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            if let Some(j) = b[i + 1..].iter().position(|&c| c == b'}') {
                let inside = &s[i + 1..i + 1 + j];
                if !inside.is_empty()
                    && inside.len() <= 32
                    && inside
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b':' | b'-'))
                {
                    *m.entry(format!("{{{inside}}}")).or_insert(0) += 1;
                    i += j + 2;
                    continue;
                }
            }
        } else if b[i] == b'%' && i + 1 < b.len() {
            if b[i + 1] == b'%' {
                i += 2;
                continue;
            }
            let mut k = i + 1;
            while k < b.len() && (b[k].is_ascii_digit() || matches!(b[k], b'$' | b'.' | b'-' | b'+')) {
                k += 1;
            }
            if k < b.len() && matches!(b[k], b's' | b'd' | b'i' | b'u' | b'f' | b'x' | b'X' | b'c') {
                *m.entry(s[i..=k].to_string()).or_insert(0) += 1;
                i = k + 1;
                continue;
            }
        }
        i += 1;
    }
    m
}

fn tach_the(s: &str) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            if let Some(j) = b[i + 1..].iter().position(|&c| c == b'>') {
                let inside = &s[i + 1..i + 1 + j];
                if !inside.is_empty()
                    && inside.len() <= 40
                    && inside
                        .bytes()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'/')
                    && !inside.contains('<')
                {
                    let ten = inside
                        .split(|c: char| c == '=' || c.is_whitespace())
                        .next()
                        .unwrap_or(inside)
                        .to_ascii_lowercase();
                    *m.entry(format!("<{ten}>")).or_insert(0) += 1;
                    i += j + 2;
                    continue;
                }
            }
        }
        i += 1;
    }
    m
}

/// Kiểm tra toàn bộ cặp `(goc, dich)` và trả về báo cáo QA (lưu tối đa 50 mẫu lỗi).
pub fn kiem_tra<'a>(cap: impl IntoIterator<Item = (&'a str, &'a str)>) -> BaoCaoQa {
    let mut bc = BaoCaoQa::default();
    for (goc, dich) in cap {
        let g = goc.trim();
        let d = dich.trim();
        if g.is_empty() || d.is_empty() {
            continue;
        }
        bc.tong_da_dich += 1;

        let bien_g = tach_bien(g);
        let bien_d = tach_bien(d);
        if bien_g != bien_d {
            bc.lech_bien += 1;
            if bc.mau_loi.len() < 50 {
                bc.mau_loi.push(LoiDich {
                    goc: g.to_string(),
                    dich: d.to_string(),
                    loai: LoaiLoi::LechBien,
                    chi_tiet: "Lệch biến định dạng ({0}/%s)".into(),
                });
            }
            continue;
        }

        let the_g = tach_the(g);
        let the_d = tach_the(d);
        if the_g != the_d {
            bc.lech_the += 1;
            if bc.mau_loi.len() < 50 {
                bc.mau_loi.push(LoiDich {
                    goc: g.to_string(),
                    dich: d.to_string(),
                    loai: LoaiLoi::LechThe,
                    chi_tiet: "Lệch thẻ định dạng (<color>/<b>)".into(),
                });
            }
            continue;
        }

        let so_tu_chu = g
            .split_whitespace()
            .filter(|w| w.chars().any(|c| c.is_ascii_alphabetic()))
            .count();
        if g == d && so_tu_chu >= 3 {
            bc.chua_dich += 1;
            if bc.mau_loi.len() < 50 {
                bc.mau_loi.push(LoiDich {
                    goc: g.to_string(),
                    dich: d.to_string(),
                    loai: LoaiLoi::ChuaDich,
                    chi_tiet: "Chưa dịch (giống bản gốc)".into(),
                });
            }
            continue;
        }

        let lg = g.chars().count();
        let ld = d.chars().count();
        if (4..=30).contains(&lg) && ld > lg * 3 + 12 {
            bc.qua_dai += 1;
            if bc.mau_loi.len() < 50 {
                bc.mau_loi.push(LoiDich {
                    goc: g.to_string(),
                    dich: d.to_string(),
                    loai: LoaiLoi::QuaDai,
                    chi_tiet: format!("Dịch quá dài ({ld} vs {lg} ký tự)"),
                });
            }
        }
    }
    bc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phat_hien_lech_bien_va_the_va_chua_dich() {
        let ds = vec![
            ("Deal {0} damage to {target}.", "Gây {0} sát thương lên {target}."),
            ("Deal {0} damage", "Gây sát thương"),
            ("<color=red>Warning</color>", "Cảnh báo"),
            ("Press E to open the door", "Press E to open the door"),
            ("Play", "Bắt đầu trò chơi phiêu lưu mới siêu dài vượt khung giao diện nút bấm"),
        ];
        let bc = kiem_tra(ds);
        assert_eq!(bc.tong_da_dich, 5);
        assert_eq!(bc.lech_bien, 1);
        assert_eq!(bc.lech_the, 1);
        assert_eq!(bc.chua_dich, 1);
        assert_eq!(bc.qua_dai, 1);
        assert_eq!(bc.tong_loi(), 4);
    }
}
