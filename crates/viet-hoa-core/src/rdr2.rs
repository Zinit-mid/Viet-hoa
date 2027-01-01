//! Hỗ trợ nhận diện, kiểm tra thẻ mã và đóng gói Lenny's Mod Loader (LML) cho Red Dead Redemption 2 (RAGE Engine).

use std::collections::BTreeMap;
use std::path::Path;

/// Thông tin kiểm tra thư mục cài đặt Red Dead Redemption 2.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KiemTraThuMucRdr2 {
    pub co_rdr2_exe: bool,
    pub so_file_rpf: usize,
    pub tong_bytes_rpf: u64,
    pub co_oodle_dll: bool,
    pub co_lml_vfs: bool,
    pub co_asi_loader: bool,
    pub co_thu_muc_lml_viet_hoa: bool,
}

impl KiemTraThuMucRdr2 {
    pub fn la_thu_muc_rdr2(&self) -> bool {
        self.co_rdr2_exe || self.so_file_rpf > 0
    }

    pub fn san_sang_cai_lml(&self) -> bool {
        self.co_lml_vfs && self.co_asi_loader
    }
}

/// Header 16 byte của gói RPF8 trong Red Dead Redemption 2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rpf8Header {
    pub entry_count: u32,
    pub names_length: u32,
    pub decryption_tag: u32,
    pub platform_id: u16,
}

impl Rpf8Header {
    pub fn doc(buf: &[u8]) -> Option<Self> {
        if !la_rpf8_header(buf) {
            return None;
        }
        Some(Self {
            entry_count: u32::from_le_bytes(buf[4..8].try_into().ok()?),
            names_length: u32::from_le_bytes(buf[8..12].try_into().ok()?),
            decryption_tag: u32::from_le_bytes(buf[12..16].try_into().ok()?),
            platform_id: if buf.len() >= 18 {
                u16::from_le_bytes(buf[16..18].try_into().ok()?)
            } else {
                0
            },
        })
    }
}

/// Kiểm tra header một buffer có phải gói RPF8 của RDR2 không (`b"RPF8"`).
pub fn la_rpf8_header(buf: &[u8]) -> bool {
    buf.len() >= 16 && &buf[0..4] == b"RPF8"
}

/// Mức ưu tiên dịch cho RDR2 để người chơi dịch phần giao diện/cốt truyện chơi được ngay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UuTienRdr2 {
    GiaoDien = 1,
    CotTruyen = 2,
    TheGioiMo = 3,
}

pub fn phan_loai_tep_yldb(ten_tep: &str) -> UuTienRdr2 {
    let t = ten_tep.to_lowercase();
    if t.contains("global")
        || t.contains("menu")
        || t.contains("pause")
        || t.contains("hud")
        || t.contains("ui")
        || t.contains("shop")
        || t.contains("weapon")
        || t.contains("horse")
        || t.contains("item")
        || t.contains("mp_")
        || t.contains("help")
    {
        UuTienRdr2::GiaoDien
    } else if t.contains("story")
        || t.contains("mission")
        || t.contains("journal")
        || t.contains("chapter")
        || t.contains("epilogue")
        || t.contains("cutscene")
        || t.contains("gang")
    {
        UuTienRdr2::CotTruyen
    } else {
        UuTienRdr2::TheGioiMo
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MucChuRdr2 {
    pub tep: String,
    pub khoa: String,
    pub goc: String,
    pub uu_tien: UuTienRdr2,
}

/// Đọc các entry `(key, text)` từ file XML xuất từ CodeWalker RDR2 (`.yldb.xml`).
/// Hỗ trợ dạng `<Item key="...">text</Item>` hoặc `<Entry><Key>...</Key><Text>...</Text></Entry>`.
pub fn doc_codewalker_xml(xml: &str, ten_tep: &str) -> Vec<MucChuRdr2> {
    let uu_tien = phan_loai_tep_yldb(ten_tep);
    let mut out = Vec::new();
    let mut pos = 0;

    // Dạng 1: <Item key="...">...</Item>
    while let Some(rel) = xml[pos..].find("<Item ") {
        let start = pos + rel;
        let Some(tag_end_rel) = xml[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_end_rel;
        let attrs = &xml[start + 6..tag_end];
        let key = lay_thuoc_tinh(attrs, "key").or_else(|| lay_thuoc_tinh(attrs, "hash"));
        if let Some(close_rel) = xml[tag_end + 1..].find("</Item>") {
            let body = &xml[tag_end + 1..tag_end + 1 + close_rel];
            if let Some(k) = key {
                let text = unescape_xml(body.trim());
                if !text.is_empty() {
                    out.push(MucChuRdr2 {
                        tep: ten_tep.to_string(),
                        khoa: k,
                        goc: text,
                        uu_tien,
                    });
                }
            }
            pos = tag_end + 1 + close_rel + 7;
        } else {
            break;
        }
    }

    if !out.is_empty() {
        return out;
    }

    // Dạng 2: <Entry>...<Key>...</Key>...<Text>...</Text>...</Entry>
    pos = 0;
    while let Some(rel) = xml[pos..].find("<Entry>") {
        let start = pos + rel + 7;
        let Some(close_rel) = xml[start..].find("</Entry>") else {
            break;
        };
        let block = &xml[start..start + close_rel];
        if let (Some(k), Some(t)) = (lay_the(block, "Key"), lay_the(block, "Text")) {
            let text = unescape_xml(t.trim());
            if !text.is_empty() {
                out.push(MucChuRdr2 {
                    tep: ten_tep.to_string(),
                    khoa: unescape_xml(k.trim()),
                    goc: text,
                    uu_tien,
                });
            }
        }
        pos = start + close_rel + 8;
    }

    out
}

/// Ghi đè bản dịch tiếng Việt vào file XML CodeWalker gốc (giữ nguyên cấu trúc/key).
pub fn ghi_codewalker_xml(
    xml_goc: &str,
    bo_nho: &BTreeMap<String, String>,
    bien_doi: Option<&dyn Fn(&str) -> String>,
) -> String {
    let mut out = String::with_capacity(xml_goc.len());
    let mut pos = 0;

    while let Some(rel) = xml_goc[pos..].find("<Item ") {
        let start = pos + rel;
        let Some(tag_end_rel) = xml_goc[start..].find('>') else {
            break;
        };
        let tag_end = start + tag_end_rel;
        let Some(close_rel) = xml_goc[tag_end + 1..].find("</Item>") else {
            break;
        };
        let body_start = tag_end + 1;
        let body_end = body_start + close_rel;
        out.push_str(&xml_goc[pos..body_start]);

        let raw_body = &xml_goc[body_start..body_end];
        let goc = unescape_xml(raw_body.trim());
        if let Some(dich) = bo_nho.get(&goc) {
            let final_txt = match bien_doi {
                Some(f) => f(dich),
                None => dich.clone(),
            };
            out.push_str(&escape_xml(&final_txt));
        } else {
            out.push_str(raw_body);
        }
        pos = body_end;
    }
    out.push_str(&xml_goc[pos..]);
    out
}

/// Lọc đường dẫn `.yldb` trong `.rpf`: ưu tiên tiếng Anh (`american`/`english`), bỏ qua các ngôn ngữ khác.
pub fn la_tep_tieng_anh_rdr2(vpath: &str) -> bool {
    let low = vpath.to_lowercase().replace('\\', "/");
    if !low.ends_with(".yldb") {
        return false;
    }
    const NGON_NGU_KHAC: &[&str] = &[
        "french",
        "german",
        "italian",
        "spanish",
        "mexican",
        "polish",
        "russian",
        "japanese",
        "korean",
        "chinese",
        "portuguese",
        "brazilian",
        "latam",
        "tchinese",
        "schinese",
    ];
    for lang in NGON_NGU_KHAC {
        if low.contains(lang) {
            return false;
        }
    }
    true
}

/// Tách đường dẫn tương đối cho Lenny's Mod Loader từ virtual path của OpenRAGE
/// (vd `update_1.rpf/x64/data/lang/american/global.yldb` -> `x64/data/lang/american/global.yldb`).
pub fn duong_dan_lml_tu_vpath(vpath: &str) -> String {
    let s = chuan_hoa_duong_dan_lml(vpath);
    if let Some(pos) = s.to_lowercase().rfind(".rpf/") {
        return s[pos + 5..].trim_start_matches('/').to_string();
    }
    s
}

/// Đọc các entry `(key, text)` từ file `.oxt` (OpenIV / OpenRAGE xuất từ `.yldb`).
pub fn doc_oxt(oxt: &str, ten_tep: &str) -> Vec<MucChuRdr2> {
    let uu_tien = phan_loai_tep_yldb(ten_tep);
    let mut out = Vec::new();
    for line in oxt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed == "{"
            || trimmed == "}"
            || trimmed.starts_with("Version ")
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
        {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.is_empty() || val.is_empty() {
            continue;
        }
        out.push(MucChuRdr2 {
            tep: ten_tep.to_string(),
            khoa: key.to_string(),
            goc: val.to_string(),
            uu_tien,
        });
    }
    out
}

/// Ghi đè bản dịch vào file `.oxt` gốc (giữ nguyên header, dấu ngoặc và key); trả về `(nội_dung_mới, số_câu_đã_thay)`.
pub fn ghi_oxt(
    oxt_goc: &str,
    bo_nho: &BTreeMap<String, String>,
    bien_doi: Option<&dyn Fn(&str) -> String>,
) -> (String, usize) {
    let mut out = String::with_capacity(oxt_goc.len());
    let mut da_thay = 0usize;
    for line in oxt_goc.split_inclusive('\n') {
        let (content, eol) = if let Some(s) = line.strip_suffix("\r\n") {
            (s, "\r\n")
        } else if let Some(s) = line.strip_suffix('\n') {
            (s, "\n")
        } else {
            (line, "")
        };
        let trimmed = content.trim();
        let la_muc = !trimmed.is_empty()
            && trimmed != "{"
            && trimmed != "}"
            && !trimmed.starts_with("Version ")
            && !trimmed.starts_with("//")
            && !trimmed.starts_with('#');
        if la_muc {
            if let Some(eq_idx) = content.find('=') {
                let left = &content[..eq_idx];
                let right = content[eq_idx + 1..].trim();
                if let Some(dich) = bo_nho.get(right) {
                    let final_txt = match bien_doi {
                        Some(f) => f(dich),
                        None => dich.clone(),
                    };
                    let sach = final_txt.replace("\r\n", "\\n").replace('\n', "\\n");
                    out.push_str(left);
                    out.push_str("= ");
                    out.push_str(&sach);
                    out.push_str(eol);
                    da_thay += 1;
                    continue;
                }
            }
        }
        out.push_str(line);
    }
    (out, da_thay)
}

fn lay_thuoc_tinh(attrs: &str, ten: &str) -> Option<String> {
    let pat = format!("{ten}=\"");
    let idx = attrs.find(&pat)?;
    let rest = &attrs[idx + pat.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn lay_the<'a>(block: &'a str, ten: &str) -> Option<&'a str> {
    let open = format!("<{ten}>");
    let close = format!("</{ten}>");
    let a = block.find(&open)? + open.len();
    let b = block[a..].find(&close)? + a;
    Some(&block[a..b])
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Quét nhanh thư mục gốc của Red Dead Redemption 2 (chỉ đọc tầng gốc, không đệ quy sâu).
pub fn kiem_tra_thu_muc(thu_muc: &Path) -> KiemTraThuMucRdr2 {
    let mut kq = KiemTraThuMucRdr2::default();
    let Ok(rd) = std::fs::read_dir(thu_muc) else {
        return kq;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let ten = entry.file_name().to_string_lossy().to_lowercase();
        if entry.file_type().is_ok_and(|t| t.is_file()) {
            if ten == "rdr2.exe" {
                kq.co_rdr2_exe = true;
            } else if ten.ends_with(".rpf") {
                kq.so_file_rpf += 1;
                kq.tong_bytes_rpf += entry.metadata().map(|m| m.len()).unwrap_or(0);
            } else if ten.starts_with("oo2core_") && ten.ends_with(".dll") {
                kq.co_oodle_dll = true;
            } else if ten == "vfs.asi" {
                kq.co_lml_vfs = true;
            } else if ten == "dinput8.dll" || ten == "version.dll" {
                kq.co_asi_loader = true;
            }
        } else if ten == "lml" && p.join("VietHoa").is_dir() {
            kq.co_thu_muc_lml_viet_hoa = true;
        }
    }
    kq
}

/// Tách các thẻ định dạng đặc thù của RAGE / RDR2 (`~COLOR_RED~`, `~INPUT_CONTEXT~`, `~1~`, `~a~`, `~n~`).
pub fn tach_the_rdr2(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'~' {
            if let Some(rel_end) = bytes[i + 1..].iter().position(|&b| b == b'~') {
                let end = i + 1 + rel_end + 1;
                let inner = &s[i + 1..end - 1];
                if !inner.is_empty() && inner.len() <= 40 && !inner.contains('\n') && !inner.contains('\r') {
                    out.push(&s[i..end]);
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Kiểm tra bản dịch RDR2 có giữ đủ và đúng các thẻ `~...~` so với câu gốc hay không.
pub fn kiem_tra_the_rdr2(goc: &str, dich: &str) -> bool {
    let mut a = tach_the_rdr2(goc);
    let mut b = tach_the_rdr2(dich);
    a.sort_unstable();
    b.sort_unstable();
    a == b
}

pub fn chuan_hoa_duong_dan_lml(rel: &str) -> String {
    rel.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

pub fn la_file_font_rdr2(ten: &str) -> bool {
    let t = ten.to_lowercase();
    t.ends_with(".gfx") || t.ends_with(".ytd") || t.ends_with(".yft")
}

/// Tạo nội dung `install.xml` chuẩn cho Lenny's Mod Loader (LML), gồm cả `.yldb` và font `.gfx`/`.ytd` nếu có.
pub fn tao_install_xml_day_du(
    ten_mod: &str,
    cac_file_yldb: &[String],
    cac_file_font: &[String],
) -> String {
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    xml.push_str("<EasyInstall>\n");
    xml.push_str(&format!("  <Name>{}</Name>\n", escape_xml(ten_mod)));
    xml.push_str("  <Author>VietHoa App</Author>\n");
    xml.push_str("  <Version>1.0</Version>\n");
    xml.push_str("  <Description>Ban Viet hoa Red Dead Redemption 2 tao boi app VietHoa</Description>\n");
    xml.push_str("  <Resources>\n");
    for f in cac_file_yldb.iter().chain(cac_file_font.iter()) {
        let sach = chuan_hoa_duong_dan_lml(f);
        if !sach.is_empty() {
            xml.push_str(&format!(
                "    <Resource>\n      <FileReplacement>\n        <GamePath>{}</GamePath>\n        <FilePath>replace/{}</FilePath>\n      </FileReplacement>\n    </Resource>\n",
                escape_xml(&sach),
                escape_xml(&sach)
            ));
        }
    }
    xml.push_str("  </Resources>\n");
    xml.push_str("</EasyInstall>\n");
    xml
}

/// Tạo nội dung `install.xml` chuẩn cho Lenny's Mod Loader (LML).
pub fn tao_install_xml(ten_mod: &str, cac_file_yldb: &[String]) -> String {
    tao_install_xml_day_du(ten_mod, cac_file_yldb, &[])
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nhan_dien_header_rpf8() {
        let mut hdr = vec![0u8; 18];
        hdr[0..4].copy_from_slice(b"RPF8");
        hdr[4..8].copy_from_slice(&42u32.to_le_bytes());
        hdr[8..12].copy_from_slice(&1024u32.to_le_bytes());
        hdr[12..16].copy_from_slice(&0x1234u32.to_le_bytes());
        hdr[16..18].copy_from_slice(&0x79u16.to_le_bytes());
        assert!(la_rpf8_header(&hdr));
        let parsed = Rpf8Header::doc(&hdr).unwrap();
        assert_eq!(parsed.entry_count, 42);
        assert_eq!(parsed.names_length, 1024);
        assert_eq!(parsed.decryption_tag, 0x1234);
        assert_eq!(parsed.platform_id, 0x79);
        assert!(!la_rpf8_header(b"RPF7000000000000"));
        assert!(!la_rpf8_header(b"RPF8"));
    }

    #[test]
    fn phan_loai_va_doc_ghi_xml_codewalker() {
        assert_eq!(phan_loai_tep_yldb("global.yldb"), UuTienRdr2::GiaoDien);
        assert_eq!(phan_loai_tep_yldb("story_ch1.yldb"), UuTienRdr2::CotTruyen);
        assert_eq!(phan_loai_tep_yldb("ambient_val.yldb"), UuTienRdr2::TheGioiMo);

        let xml = r#"<TextDatabase>
  <Item key="0x1234ABCD">Hold ~INPUT_CONTEXT~ to mount &amp; ride.</Item>
  <Item key="0x5678EF01">Arthur Morgan</Item>
</TextDatabase>"#;
        let muc = doc_codewalker_xml(xml, "global.yldb.xml");
        assert_eq!(muc.len(), 2);
        assert_eq!(muc[0].khoa, "0x1234ABCD");
        assert_eq!(muc[0].goc, "Hold ~INPUT_CONTEXT~ to mount & ride.");
        assert_eq!(muc[0].uu_tien, UuTienRdr2::GiaoDien);

        let mut bo_nho = BTreeMap::new();
        bo_nho.insert(
            "Hold ~INPUT_CONTEXT~ to mount & ride.".to_string(),
            "Giữ ~INPUT_CONTEXT~ để lên ngựa & cưỡi.".to_string(),
        );
        let ra = ghi_codewalker_xml(xml, &bo_nho, None);
        assert!(ra.contains("Giữ ~INPUT_CONTEXT~ để lên ngựa &amp; cưỡi."));
        assert!(ra.contains("<Item key=\"0x5678EF01\">Arthur Morgan</Item>"));
    }

    #[test]
    fn tach_va_kiem_tra_the_rdr2() {
        let goc = "Press ~INPUT_CONTEXT~ to talk to ~COLOR_YELLOW~Dutch~s~.~n~Reward: $~1~";
        let dung = "Nhấn ~INPUT_CONTEXT~ để nói chuyện với ~COLOR_YELLOW~Dutch~s~.~n~Thưởng: $~1~";
        let thieu = "Nhấn để nói chuyện với Dutch.";

        let the = tach_the_rdr2(goc);
        assert_eq!(
            the,
            vec!["~INPUT_CONTEXT~", "~COLOR_YELLOW~", "~s~", "~n~", "~1~"]
        );
        assert!(kiem_tra_the_rdr2(goc, dung));
        assert!(!kiem_tra_the_rdr2(goc, thieu));
    }

    #[test]
    fn tao_install_xml_hop_le() {
        let xml = tao_install_xml("Viet Hoa RDR2", &["x64/data/lang/american/global.yldb".into()]);
        assert!(xml.contains("<Name>Viet Hoa RDR2</Name>"));
        assert!(xml.contains("<GamePath>x64/data/lang/american/global.yldb</GamePath>"));
        assert!(xml.contains("<FilePath>replace/x64/data/lang/american/global.yldb</FilePath>"));
    }

    #[test]
    fn kiem_tra_thu_muc_gia() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("RDR2.exe"), b"MZ").unwrap();
        std::fs::write(dir.path().join("update_1.rpf"), b"RPF8").unwrap();
        std::fs::write(dir.path().join("oo2core_5_win64.dll"), b"MZ").unwrap();
        std::fs::write(dir.path().join("vfs.asi"), b"MZ").unwrap();
        std::fs::write(dir.path().join("dinput8.dll"), b"MZ").unwrap();

        let kq = kiem_tra_thu_muc(dir.path());
        assert!(kq.la_thu_muc_rdr2());
        assert!(kq.co_rdr2_exe);
        assert_eq!(kq.so_file_rpf, 1);
        assert!(kq.co_oodle_dll);
        assert!(kq.san_sang_cai_lml());
    }

    #[test]
    fn doc_ghi_oxt_va_loc_tieng_anh() {
        assert!(la_tep_tieng_anh_rdr2(
            "update_1.rpf/x64/data/lang/american_rel/global.yldb"
        ));
        assert!(!la_tep_tieng_anh_rdr2(
            "update_1.rpf/x64/data/lang/french_rel/global.yldb"
        ));
        assert_eq!(
            duong_dan_lml_tu_vpath("update_1.rpf/x64/data/lang/american_rel/global.yldb"),
            "x64/data/lang/american_rel/global.yldb"
        );

        let oxt = "Version 2 30\n{\n\t0x11223344 = Mount horse\n\tLABEL_B = Arthur Morgan\n}\n";
        let ds = doc_oxt(oxt, "global.yldb");
        assert_eq!(ds.len(), 2);
        assert_eq!(ds[0].khoa, "0x11223344");
        assert_eq!(ds[0].goc, "Mount horse");

        let mut bo_nho = BTreeMap::new();
        bo_nho.insert("Mount horse".to_string(), "Lên ngựa".to_string());
        let (moi, n) = ghi_oxt(oxt, &bo_nho, None);
        assert_eq!(n, 1);
        assert!(moi.contains("\t0x11223344 = Lên ngựa\n"));
        assert!(moi.contains("\tLABEL_B = Arthur Morgan\n"));
    }
}
