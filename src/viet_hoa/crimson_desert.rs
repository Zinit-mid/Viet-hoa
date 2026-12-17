//! Việt hóa Crimson Desert (chuyển từ viet_hoa_cd.py): đọc chữ tiếng Anh (nhóm 0020) ngay trong
//! thư mục game, dịch theo đợt (Claude / offline) vào bộ nhớ, xuất gói zip cho DMM;
//! thêm mod tăng ô chứa đồ (inventory.staticinfobody, nhóm 0008).
//! Bản thử zoom thêm hoặc di chuyển thư mục mod riêng, giữ nguyên tài nguyên gốc.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};

use super::cd_dinh_dang::{self as cd, Paloc};
use super::viec_dich::{khong_can_dich, la_cau, BangTen, ViecDich};
use crate::duong_dan;

pub struct Dot {
    pub ten: &'static str,
    pub file: &'static [&'static str],
    /// file lẫn tên và mô tả: chỉ dịch CÂU (mô tả), giữ nguyên tên / nhãn
    pub chi_cau: &'static [&'static str],
}

pub const DOT: [Dot; 3] = [
    Dot {
        ten: "Đợt 1 – menu, nhiệm vụ, hội thoại cốt truyện, cắt cảnh",
        file: &[
            "ui",
            "localstringinfo",
            "quest",
            "questdialog",
            "sequencer",
            "narrationdialog",
            "talktree",
            "stageclosedialog",
            "failmessage",
            "gameadvice",
            "interaction",
            "inventory",
            "equiptype",
            "symboltext",
            "minigame",
            "platformservice",
            "uisocialaction",
            "lookat",
            "board",
            "bank",
        ],
        chi_cau: &[],
    },
    Dot {
        ten: "Đợt 2 – lời thoại chiến đấu / đi đường, mô tả vật phẩm, phe phái, kỹ năng, sự kiện",
        file: &[
            "aidialog",
            "item",
            "multichange",
            "gimmick",
            "character",
            "npc",
            "faction",
            "patterndescription",
            "managementbuff",
            "managementneedssynergy",
            "globalgameevent",
            "entitlement",
            "housingobject",
            "sublevel",
            "house",
            "housingroom",
            "housingobjectgroup",
            "socket",
        ],
        chi_cau: &[
            "item",
            "multichange",
            "gimmick",
            "character",
            "npc",
            "faction",
            "housingobject",
        ],
    },
    Dot {
        ten: "Đợt 3 – bách khoa (knowledge): nhân vật, vùng đất, sinh vật, lịch sử",
        file: &["knowledge"],
        chi_cau: &["knowledge"],
    },
];

/// File chỉ chứa tên → bảng tên riêng (giữ nguyên, không dịch)
const FILE_TEN: &[&str] = &[
    "npcname",
    "character",
    "region",
    "faction",
    "factionoperationgroup",
    "item",
    "itemgroup",
    "housingobject",
    "dyecolorgroup",
    "personality",
];

const HUONG_DAN: &str = "Bạn là dịch giả chuyên Việt hóa game. Game: Crimson Desert (nhập vai thế giới mở, trung cổ kỳ ảo; \
nhân vật chính Kliff, thủ lĩnh nhóm lính đánh thuê Greymanes; lục địa Pywel).
Bạn nhận một mảng JSON các chuỗi tiếng Anh lấy từ file chữ của game và trả về mảng JSON các bản dịch tiếng Việt.

Quy tắc bắt buộc:
- CHỈ trả về một mảng JSON hợp lệ, CÙNG SỐ PHẦN TỬ, CÙNG THỨ TỰ. Không giải thích, không ```.
- GIỮ NGUYÊN tiếng Anh: tên nhân vật, tên người, địa danh, phe phái, tổ chức, tên vật phẩm, tên trang bị, \
tên kỹ năng riêng, và mọi từ trong danh sách \"Giữ nguyên\" nếu có.
- Giữ NGUYÊN từng ký tự các thẻ: <br/>, <...>, {...} (VD {Key:Key_Jump}, {Param1}), [EMPTY]. Không dịch, không thêm, không bớt thẻ.
- Giữ nguyên số, ký hiệu, khoảng trắng đầu/cuối và cách xuống dòng.
- Văn phong tự nhiên như phụ đề phim kỳ ảo/cổ trang. Xưng hô hợp ngữ cảnh \
(ta – ngươi, tôi – ngài, anh – em, ta – các ngươi...).
- Menu, nút bấm, tiêu đề nhiệm vụ: ngắn gọn, rõ nghĩa như game Việt hóa chính thức.
- Chuỗi chỉ gồm tên riêng hoặc không có gì để dịch: trả lại y nguyên.";

pub const TEN_GOI: &str = "VietHoa_CrimsonDesert.zip";

pub struct CrimsonDesert {
    pub thu_muc_game: PathBuf,
    pub(super) nhom: BTreeMap<String, Paloc>,
    pub viec: ViecDich,
    /// Game đổi chữ so với lần đọc trước (sau bản cập nhật): câu báo để hiện, None = không đổi / lần đầu.
    pub thay_doi: Option<String>,
}

/// So danh mục chữ tiếng Anh cũ / mới theo (file, khóa) – ý tưởng "catalog diff" của
/// Crimson Desert Localization Builder (user18956325, MIT). → (mới, đổi nội dung, bị bỏ, dòng liệt kê).
pub fn so_danh_muc(
    cu: &HashMap<String, String>,
    moi: &[(String, String)],
) -> (usize, usize, usize, Vec<String>) {
    let (mut so_moi, mut so_doi, mut ds) = (0, 0, Vec::new());
    let mut thay = std::collections::HashSet::new();
    for (k, v) in moi {
        thay.insert(k.as_str());
        let bam = format!("{:x}", md5::compute(v.as_bytes()));
        match cu.get(k) {
            None => {
                so_moi += 1;
                ds.push(format!("MỚI\t{k}\t{v}"));
            }
            Some(b) if *b != bam => {
                so_doi += 1;
                ds.push(format!("ĐỔI\t{k}\t{v}"));
            }
            _ => {}
        }
    }
    let bo = cu.keys().filter(|k| !thay.contains(k.as_str())).count();
    (so_moi, so_doi, bo, ds)
}

impl CrimsonDesert {
    pub fn thu_muc_du_lieu() -> PathBuf {
        duong_dan::viet_hoa_game().join("crimson_desert")
    }

    /// Đọc chữ tiếng Anh của game + bộ nhớ dịch đã có.
    pub fn nap(thu_muc_game: &Path) -> Result<Self> {
        let tm = thu_muc_game.join("0020");
        if !tm.join("0.pamt").is_file() {
            return Err(anyhow!(
                "không thấy thư mục chữ tiếng Anh (0020) trong thư mục game"
            ));
        }
        let nhom = cd::doc_nhom(&tm)?;
        let bang_ten = BangTen::tao(
            FILE_TEN
                .iter()
                .filter_map(|f| nhom.get(*f))
                .flat_map(|p| p.ds.iter().map(|x| x.2.as_str())),
        );
        let du_lieu = Self::thu_muc_du_lieu();
        std::fs::create_dir_all(&du_lieu)?;
        let mut viec = ViecDich::moi(du_lieu, HUONG_DAN, bang_ten);
        viec.ten_game = "Crimson Desert".into();
        let mut cd = Self {
            thu_muc_game: thu_muc_game.to_path_buf(),
            nhom,
            viec,
            thay_doi: None,
        };
        // chỉ để báo, lỗi gì cũng bỏ qua
        cd.thay_doi = cd.ghi_danh_muc().ok().flatten();
        Ok(cd)
    }

    /// So chữ tiếng Anh với lần đọc trước (`danh_muc_en.tsv`: file/khóa → md5 chữ), ghi danh sách câu
    /// mới / đổi ra `thay_doi_ban_game.txt`, rồi lưu danh mục mới. Câu mới / đổi tự hiện trong số "còn"
    /// cần dịch vì bộ nhớ dịch tra theo nguyên văn tiếng Anh.
    fn ghi_danh_muc(&self) -> Result<Option<String>> {
        let du_lieu = Self::thu_muc_du_lieu();
        let tep = du_lieu.join("danh_muc_en.tsv");
        let moi: Vec<(String, String)> = self
            .nhom
            .iter()
            .flat_map(|(f, p)| {
                p.ds.iter()
                    .map(move |(_, k, v)| (format!("{f}/{k}"), v.clone()))
            })
            .collect();
        let cu: Option<HashMap<String, String>> = std::fs::read_to_string(&tep).ok().map(|s| {
            s.lines()
                .filter_map(|d| d.split_once('\t'))
                .map(|(k, b)| (k.to_string(), b.to_string()))
                .collect()
        });
        let bao = match &cu {
            Some(cu) if !cu.is_empty() => {
                let (so_moi, so_doi, bo, ds) = so_danh_muc(cu, &moi);
                if so_moi + so_doi + bo == 0 {
                    return Ok(None);
                }
                let ds_tep = du_lieu.join("thay_doi_ban_game.txt");
                std::fs::write(&ds_tep, ds.join("\n"))?;
                Some(format!(
                    "Game đã đổi chữ so với lần đọc trước: {so_moi} câu mới, {so_doi} câu đổi nội dung, {bo} câu bị bỏ. \
Câu mới / đổi đã tính vào số \"còn\" để dịch thêm (danh sách: {}).",
                    ds_tep.display()
                ))
            }
            _ => None,
        };
        let mut s = String::with_capacity(moi.len() * 48);
        for (k, v) in &moi {
            s += &format!("{k}\t{:x}\n", md5::compute(v.as_bytes()));
        }
        let t = du_lieu.join("danh_muc_en.tsv.tam");
        std::fs::write(&t, s)?;
        std::fs::rename(&t, &tep)?;
        Ok(bao)
    }

    /// Chuỗi v trong file f có thuộc diện dịch không (luật của đợt chứa file f).
    fn nen_dich(&self, f: &str, v: &str, dot: Option<usize>) -> bool {
        if khong_can_dich(v) || self.viec.bang_ten.la_ten(v) {
            return false;
        }
        let Some(d) = dot.or_else(|| DOT.iter().position(|x| x.file.contains(&f))) else {
            return false;
        };
        !(DOT[d].chi_cau.contains(&f) && !la_cau(v))
    }

    fn chuoi_viet_hoa(&self) -> Vec<&str> {
        let mut ds = Vec::new();
        for (dot, nhom) in DOT.iter().enumerate() {
            for &f in nhom.file {
                if let Some(p) = self.nhom.get(f) {
                    ds.extend(
                        p.ds.iter()
                            .map(|x| x.2.as_str())
                            .filter(|v| self.nen_dich(f, v, Some(dot))),
                    );
                }
            }
        }
        ds
    }

    /// Gộp cả ba nhóm trước khi lọc bộ nhớ và loại câu trùng.
    pub fn cau_can_dich(&self) -> Vec<String> {
        self.viec.cau_can_dich(self.chuoi_viet_hoa())
    }

    pub fn thong_ke(&self) -> (usize, usize, usize, usize) {
        let ds = self.chuoi_viet_hoa();
        let tat_ca: std::collections::HashSet<&str> = ds.iter().copied().collect();
        let con = self.viec.cau_can_dich(ds);
        let da = {
            let bn = self.viec.bo_nho.lock().unwrap_or_else(|e| e.into_inner());
            tat_ca.iter().filter(|v| bn.contains_key(**v)).count()
        };
        (
            tat_ca.len(),
            da,
            con.len(),
            con.iter().map(|v| v.chars().count()).sum(),
        )
    }

    /// Ghi gói zip cho DMM: VietHoa_CrimsonDesert/0020/gamedata/stringtable/binary__/eng/*.paloc
    /// Trả số câu tiếng Việt đã đưa vào.
    pub fn xuat_goi(&self, duong_zip: &Path) -> Result<usize> {
        let bn = self
            .viec
            .bo_nho
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let tam = duong_zip.with_extension("zip.tam");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&tam)?);
        let tuy = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let mut tong = 0;
        let mut cac_file: Vec<&str> = DOT.iter().flat_map(|d| d.file.iter().copied()).collect();
        cac_file.sort();
        cac_file.dedup();
        for f in cac_file {
            let Some(p) = self.nhom.get(f) else { continue };
            let dich: HashMap<String, String> =
                p.ds.iter()
                    .filter_map(|(_, k, v)| {
                        let vi = bn.get(v)?;
                        (vi != v && self.nen_dich(f, v, None)).then(|| (k.clone(), vi.clone()))
                    })
                    .collect();
            if dich.is_empty() {
                continue;
            }
            let (b, so) = cd::dong_goi_paloc(p, &dich);
            z.start_file(
                format!("VietHoa_CrimsonDesert/0020/gamedata/stringtable/binary__/eng/{f}.paloc"),
                tuy,
            )?;
            z.write_all(&b)?;
            tong += so;
        }
        z.finish()?;
        std::fs::rename(&tam, duong_zip).context("ghi gói zip")?;
        Ok(tong)
    }

    // ---------------- mod tăng ô chứa đồ ----------------

    /// Đọc inventory.staticinfobody của bản game đang cài, tạo 2 mod DMM (JSON vá byte):
    /// TangO_1440_AnToan.json (balo / kho thành phố 732, còn lại 1440) và TangO_1440_TatCa.json.
    pub fn tao_mod_tui_do(&self, thu_ra: &Path) -> Result<Vec<String>> {
        let nhom = self.thu_muc_game.join("0008");
        let ds = cd::doc_pamt(&nhom.join("0.pamt"))?;
        let f = ds
            .iter()
            .find(|f| f.ten == "inventory" && f.duoi == ".staticinfobody")
            .ok_or_else(|| anyhow!("không thấy file inventory.staticinfobody trong nhóm 0008"))?;
        let game_file = format!("{}/{}{}", f.thu_muc, f.ten, f.duoi);
        let b = cd::doc_tep(&nhom, f)?;
        let dau = ds
            .iter()
            .find(|f| f.ten == "inventory" && f.duoi == ".staticinfoheader")
            .and_then(|f| cd::doc_tep(&nhom, f).ok());
        let (kq, bao_cao) = tim_o_chua(&b, dau.as_deref());
        if kq.is_empty() {
            return Err(anyhow!(
                "không tìm thấy ô chứa đồ nào – {}",
                bao_cao.join("; ")
            ));
        }
        std::fs::create_dir_all(thu_ra)?;
        for (tui, ten, mo_ta) in [
            (
                732,
                "TangO_1440_AnToan.json",
                "balo 732 ô (mức an toàn), kho / tủ / sưu tầm 1440 ô",
            ),
            (
                1440,
                "TangO_1440_TatCa.json",
                "TẤT CẢ 1440 ô kể cả balo (vượt mức an toàn)",
            ),
        ] {
            let j = json_mod_tui_do(&kq, tui, mo_ta, &game_file);
            duong_dan::ghi_file(
                &thu_ra.join(ten),
                serde_json::to_string_pretty(&j)?.as_bytes(),
            )?;
        }
        Ok(bao_cao)
    }
}

/// Quét lại dữ liệu game đang cài trong nhóm `0008` trước khi tạo mod (để khớp bản game mới cập nhật).
pub fn quet_lai_game(thu_muc_game: &Path) -> Result<String> {
    let nhom = thu_muc_game.join("0008");
    let ds = cd::doc_pamt(&nhom.join("0.pamt"))?;
    let mut bao = vec![format!(
        "Đã quét lại bản game đang cài ({} tệp trong nhóm 0008).",
        ds.len()
    )];
    if let Some(f) = ds
        .iter()
        .find(|f| f.ten == "inventory" && f.duoi == ".staticinfobody")
    {
        let b = cd::doc_tep(&nhom, f)?;
        let dau = ds
            .iter()
            .find(|f| f.ten == "inventory" && f.duoi == ".staticinfoheader")
            .and_then(|h| cd::doc_tep(&nhom, h).ok());
        let (kq, _) = tim_o_chua(&b, dau.as_deref());
        bao.push(format!(
            "• Ô chứa đồ: {}/{}{} ({} byte, tìm thấy {}/{} loại kho/túi)",
            f.thu_muc,
            f.ten,
            f.duoi,
            b.len(),
            kq.len(),
            O_CHUA.len()
        ));
    } else {
        bao.push("• Không thấy inventory.staticinfobody trong nhóm 0008.".to_string());
    }
    if let Some(f) = ds
        .iter()
        .find(|f| f.ten == "levelgimmicksceneobjectinfo" && f.duoi == ".staticinfobody")
    {
        let b = cd::doc_tep(&nhom, f)?;
        bao.push(format!(
            "• Rương hiếm: {}/{}{} ({} byte)",
            f.thu_muc,
            f.ten,
            f.duoi,
            b.len()
        ));
    }
    bao.push("Lưu ý: Trước khi tạo mod mới, hãy Unmount/tắt mod cũ trong DMM để tránh đọc nhầm file đã vá.".to_string());
    Ok(bao.join("\n"))
}

/// Bảng chỉ mục của file .staticinfoheader: (tên bản ghi, vị trí, cỡ). Thử các độ rộng số đếm / mã khác nhau
/// (mỗi bảng một kiểu) và nhận kiểu khớp đúng hết file.
fn doc_chi_muc(h: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    let rd = |o: usize, n: usize| -> Option<usize> {
        let s = h.get(o..o + n)?;
        Some(
            s.iter()
                .enumerate()
                .fold(0usize, |v, (i, b)| v | ((*b as usize) << (8 * i))),
        )
    };
    for cw in [2usize, 4] {
        for kw in [2usize, 4] {
            let Some(n) = rd(0, cw) else { continue };
            let (mut p, mut ra, mut ok) = (cw, Vec::new(), true);
            for _ in 0..n {
                let Some(l) = rd(p + kw, 4).filter(|l| *l < 300) else {
                    ok = false;
                    break;
                };
                let (Some(nm), Some(o), Some(sz)) = (
                    h.get(p + kw + 4..p + kw + 4 + l),
                    rd(p + kw + 4 + l, 4),
                    rd(p + kw + 8 + l, 4),
                ) else {
                    ok = false;
                    break;
                };
                ra.push((String::from_utf8_lossy(nm).into_owned(), o, sz));
                p += kw + 12 + l;
            }
            if ok && p == h.len() {
                return Some(ra);
            }
        }
    }
    None
}

/// Tạo MỘT bản mod "hiện rương hiếm trên bản đồ" với khoảng cách tùy chọn (mét), JSON vá byte cho DMM.
/// Tìm bản ghi theo TÊN nên game cập nhật chỉ cần bấm tạo lại.
pub fn tao_mod_ruong(
    thu_muc_game: &Path,
    thu_ra: &Path,
    khoang_cach_m: u32,
) -> Result<Vec<String>> {
    anyhow::ensure!(khoang_cach_m > 0, "Khoảng cách hiển thị phải lớn hơn 0 m");
    let nhom = thu_muc_game.join("0008");
    let ds = cd::doc_pamt(&nhom.join("0.pamt"))?;
    let ten = "levelgimmicksceneobjectinfo";
    let tim = |duoi: &str| {
        ds.iter()
            .find(|f| f.ten == ten && f.duoi == duoi)
            .ok_or_else(|| anyhow!("không thấy {ten}{duoi} trong nhóm 0008"))
    };
    let tep = tim(".staticinfobody")?;
    let game_file = format!("{}/{}{}", tep.thu_muc, tep.ten, tep.duoi);
    let lg = cd::doc_tep(&nhom, tep)?;
    let h = cd::doc_tep(&nhom, tim(".staticinfoheader")?)?;
    let ci = doc_chi_muc(&h).ok_or_else(|| anyhow!("Không đọc được chỉ mục {ten}"))?;
    let mut bao = vec![format!(
        "Đã tạo 1 bản mod hiện rương hiếm ({khoang_cach_m} m). Tắt mod rương cũ, bật bản này rồi Mount Mods lại trong DMM."
    )];
    let mut vt_kc = Vec::new();
    for ten in ["TreasureBox", "TreasureBox_Sector"] {
        let (_, o, sz) = ci
            .iter()
            .find(|x| x.0 == ten)
            .ok_or_else(|| anyhow!("không thấy bản ghi {ten}"))?;
        let r = lg
            .get(*o..*o + *sz)
            .ok_or_else(|| anyhow!("bản ghi {ten} hỏng"))?;
        // u32(3) ngay trước f32(2.0). Không vá một số 2.0 bất kỳ.
        let mut matches = r
            .windows(8)
            .enumerate()
            .filter(|(i, w)| (26..86).contains(i) && *w == [3, 0, 0, 0, 0, 0, 0, 0x40]);
        let (i, _) = matches
            .next()
            .ok_or_else(|| anyhow!("Không xác định được bán kính {ten}"))?;
        if matches.next().is_some() || vt_kc.contains(&(*o + i + 4)) {
            return Err(anyhow!("Vị trí bán kính {ten} không duy nhất"));
        }
        vt_kc.push(*o + i + 4);
        bao.push(format!("+ {ten}: bán kính ở byte {}", *o + i + 4));
    }
    // Để game tự chọn lớp bản đồ thay vì ép lớp 5 và vô hiệu hóa chuyển lớp.
    std::fs::create_dir_all(thu_ra)?;
    let f = hex_bytes(&(khoang_cach_m as f32).to_le_bytes());
    let c1: Vec<serde_json::Value> = vt_kc
        .iter()
        .map(|o| {
            serde_json::json!({
                "offset": o,
                "label": format!("Rương hiếm: khoảng hiện trên bản đồ -> {khoang_cach_m} m"),
                "original": "00000040",
                "patched": f
            })
        })
        .collect();
    let j = serde_json::json!({
        "name": format!("Hiện rương hiếm – {khoang_cach_m}m"),
        "version": "3.0.0",
        "author": "Việt Hóa",
        "description": format!("Hiện rương hiếm trên bản đồ trong bán kính {khoang_cach_m} m (giữ biểu tượng gốc)."),
        "dmm_v3upgrade_disable": "true",
        "patches": [
            {"game_file": game_file, "changes": c1}
        ]
    });
    duong_dan::ghi_file(
        &thu_ra.join("RuongHiem.json"),
        serde_json::to_string_pretty(&j)?.as_bytes(),
    )?;
    Ok(bao)
}

fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Ô chứa đồ: (tên Việt, tên bản ghi, loại "tui" = tối đa an toàn 732 | "kho" = 1440)
const O_CHUA: &[(&str, &str, &str)] = &[
    ("Túi đồ (balo)", "Character", "tui"),
    ("Kho riêng ở trại", "CampWareHouse", "kho"),
    ("Kho thành phố / nồi Kuku", "WareHouse", "tui"),
    ("Tủ quần áo", "Housing_Dresser", "kho"),
    ("Tủ lạnh Kuku", "Housing_Refrigerator", "kho"),
    ("Biểu tượng", "Housing_Symbol", "kho"),
    ("Đồ sưu tầm", "Housing_Collecting", "kho"),
    ("Đồ hái lượm", "Housing_GatheredMaterials", "kho"),
];

pub struct OChua {
    ten_viet: &'static str,
    vt_mac_dinh: usize,
    mac_dinh: u16,
    vt_toi_da: usize,
    toi_da: u16,
    loai: &'static str,
}

/// Bản ghi: [u32 độ dài][tên][u32 mã][3 byte][u16 mặc định][4 byte][u16 tối đa]
/// Bố cục game 2.06: tên bản ghi nằm trong file header
/// [u16 số bản ghi]{[u16 mã][u32 dài][tên][u32 vị trí][u32 cỡ]}; bản ghi = [u16 mã][...][3 byte cờ][u16 mặc định][4 byte][u16 tối đa].
fn tim_theo_header(b: &[u8], h: &[u8], ten: &str) -> Option<(usize, usize)> {
    let rd32 = |o: usize| {
        h.get(o..o + 4)
            .map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize)
    };
    let n = u16::from_le_bytes([*h.first()?, *h.get(1)?]) as usize;
    let mut p = 2;
    for _ in 0..n {
        let l = rd32(p + 2)?;
        let nm = h.get(p + 6..p + 6 + l)?;
        let (o, c) = (rd32(p + 6 + l)?, rd32(p + 10 + l)?);
        p += 14 + l;
        if nm == ten.as_bytes() {
            let r = b.get(o..o + c)?;
            let i = (6..16.min(r.len().saturating_sub(3)))
                .find(|&i| r[i..i + 3] == [1, 1, 1] || r[i..i + 3] == [1, 0, 1])?;
            let a = o + i + 3;
            return (a + 8 <= b.len()).then_some((a, a + 6));
        }
    }
    None
}

pub fn tim_o_chua(b: &[u8], header: Option<&[u8]>) -> (Vec<OChua>, Vec<String>) {
    let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let mut kq = Vec::new();
    let mut bao_cao = Vec::new();
    for &(ten_viet, ten, loai) in O_CHUA {
        let ma = ten.as_bytes();
        if let Some((vd, vm)) = header.and_then(|h| tim_theo_header(b, h, ten)) {
            let (md, td) = (u16_at(vd), u16_at(vm));
            if !(1 <= md && md <= td && td <= 5000) {
                bao_cao.push(format!(
                    "- {ten_viet}: số ô lạ ({md}/{td}) – game đổi cấu trúc"
                ));
                continue;
            }
            bao_cao.push(format!("+ {ten_viet}: {md} ô (tối đa {td})"));
            kq.push(OChua {
                ten_viet,
                vt_mac_dinh: vd,
                mac_dinh: md,
                vt_toi_da: vm,
                toi_da: td,
                loai,
            });
            continue;
        }
        let vt = b.windows(ma.len()).enumerate().find_map(|(i, w)| {
            (w == ma
                && i >= 4
                && u32::from_le_bytes(b[i - 4..i].try_into().unwrap()) as usize == ma.len())
            .then_some(i)
        });
        let Some(vt) = vt else {
            bao_cao.push(format!("- {ten_viet}: không thấy bản ghi {ten}"));
            continue;
        };
        let e = vt + ma.len();
        let (vd, vm) = (e + 7, e + 13);
        if vm + 2 > b.len() {
            bao_cao.push(format!("- {ten_viet}: bản ghi lạ"));
            continue;
        }
        let (md, td) = (u16_at(vd), u16_at(vm));
        if !(1 <= md && md <= td && td <= 5000) {
            bao_cao.push(format!(
                "- {ten_viet}: số ô lạ ({md}/{td}) – game đổi cấu trúc"
            ));
            continue;
        }
        bao_cao.push(format!("+ {ten_viet}: {md} ô (tối đa {td})"));
        kq.push(OChua {
            ten_viet,
            vt_mac_dinh: vd,
            mac_dinh: md,
            vt_toi_da: vm,
            toi_da: td,
            loai,
        });
    }
    (kq, bao_cao)
}

fn hex16(v: u16) -> String {
    v.to_le_bytes().iter().map(|b| format!("{b:02X}")).collect()
}

pub fn json_mod_tui_do(
    _kq: &[OChua],
    tui_max: u16,
    mo_ta: &str,
    _game_file: &str,
) -> serde_json::Value {
    let mut intents = Vec::new();
    for &(_, ten_ma, loai) in O_CHUA {
        let (mac_dinh, toi_da) = if loai == "tui" {
            (tui_max.min(448), tui_max)
        } else {
            (1440, 1440)
        };
        intents.push(serde_json::json!({
            "entry": ten_ma,
            "field": "default_slot_count",
            "op": "set",
            "new": mac_dinh
        }));
        intents.push(serde_json::json!({
            "entry": ten_ma,
            "field": "max_slot_count",
            "op": "set",
            "new": toi_da
        }));
    }
    serde_json::json!({
        "modinfo": {
            "title": format!("Tăng ô chứa đồ – {mo_ta}"),
            "version": "3.2.0",
            "author": "Việt Hóa",
            "description": format!("{mo_ta} (chuẩn DMM V3 theo tên trường, bền qua các bản cập nhật game).")
        },
        "format": 3,
        "format_minor": 1,
        "targets": [
            {
                "file": "inventory.pabgb",
                "intents": intents
            }
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_danh_muc_dung() {
        let bam = |s: &str| format!("{:x}", md5::compute(s.as_bytes()));
        let cu: HashMap<String, String> = [
            ("ui/a".to_string(), bam("Open")),
            ("ui/b".to_string(), bam("Close")),
            ("ui/c".to_string(), bam("Gone")),
        ]
        .into_iter()
        .collect();
        let moi = vec![
            ("ui/a".to_string(), "Open".to_string()),
            ("ui/b".to_string(), "Close all".to_string()),
            ("ui/d".to_string(), "New".to_string()),
        ];
        let (m, d, b, ds) = so_danh_muc(&cu, &moi);
        assert_eq!((m, d, b), (1, 1, 1));
        assert_eq!(ds.len(), 2);
    }

    #[test]
    fn o_chua() {
        // bản ghi giả: [len][Character][u32][3 byte][u16 240][4 byte][u16 732]
        let mut b = vec![0u8; 8];
        b.extend(9u32.to_le_bytes());
        b.extend(b"Character");
        b.extend([0u8; 7]);
        b.extend(240u16.to_le_bytes());
        b.extend([0u8; 4]);
        b.extend(732u16.to_le_bytes());
        let (kq, bc) = tim_o_chua(&b, None);
        assert_eq!(kq.len(), 1, "{bc:?}");
        assert_eq!((kq[0].mac_dinh, kq[0].toi_da), (240, 732));
        let j = json_mod_tui_do(&kq, 732, "thử", "gamedata/inventory.staticinfobody");
        let c = &j["patches"][0]["changes"];
        assert_eq!(c[0]["original"], "F000");
        assert_eq!(c[0]["patched"], "DC02");
        assert_eq!(c[1]["offset"], kq[0].vt_toi_da);
    }

    /// Thử thật (chỉ đọc game, ghi ra thư mục tạm): CD=<thư mục game> cargo test -- --ignored cd_that
    #[test]
    #[ignore]
    fn cd_that() {
        let g = PathBuf::from(std::env::var("CD").unwrap());
        let v = CrimsonDesert::nap(&g).unwrap();
        println!("Việt hóa chữ => {:?}", v.thong_ke());
        let ra = std::env::temp_dir().join("viet_hoa_thu_cd");
        let _ = std::fs::remove_dir_all(&ra);
        std::fs::create_dir_all(&ra).unwrap();
        let n = v.xuat_goi(&ra.join(TEN_GOI)).unwrap();
        println!("gói: {n} câu");
        // đọc lại gói: giải nén từng .paloc, đếm câu tiếng Việt
        let mut z = zip::ZipArchive::new(std::fs::File::open(ra.join(TEN_GOI)).unwrap()).unwrap();
        let mut viet = 0;
        for i in 0..z.len() {
            let mut f = z.by_index(i).unwrap();
            let mut b = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut b).unwrap();
            let (_, nd) = cd::mo_boc(&b).unwrap();
            let p = cd::tach(&nd).unwrap();
            viet +=
                p.ds.iter()
                    .filter(|x| crate::dich::the::la_tieng_viet(&x.2))
                    .count();
            if i == 0 {
                println!("{:?}: {} câu", f.name(), p.ds.len());
            }
        }
        println!("câu có dấu Việt trong gói: {viet}");
        assert!(viet > 0);
        for s in v.tao_mod_tui_do(&ra).unwrap() {
            println!("{s}");
        }
        println!(
            "{}",
            std::fs::read_to_string(ra.join("TangO_1440_AnToan.json")).unwrap()
        );
    }
}

/// Chỉ ĐỌC game: giải nén bảng thú cưỡi / minigame thuần hóa ngựa ra `thu_ra` để phân tích
/// (nhóm 0008: bảng tĩnh; 0014: kịch bản rodeo; 0012: giao diện minigame ngựa).
pub fn xuat_bang_thu_cuoi(
    thu_muc_game: &Path,
    thu_ra: &Path,
    bao: &dyn Fn(&str),
) -> Result<Vec<String>> {
    const BANG: [&str; 4] = [
        "vehicleinfo",
        "minigamedatainfo",
        "characterinfo",
        "knowledgeinfo",
    ];
    std::fs::create_dir_all(thu_ra)?;
    let mut ra = Vec::new();
    let mut ghi =
        |nhom: &Path, f: &cd::TepPamt, tien_to: &str, ra: &mut Vec<String>| -> Result<()> {
            bao(&format!("Đang xuất {}{}...", f.ten, f.duoi));
            let ten = format!("{tien_to}{}{}", f.ten, f.duoi);
            std::fs::write(thu_ra.join(&ten), cd::doc_tep(nhom, f)?)?;
            ra.push(ten);
            Ok(())
        };
    let n8 = thu_muc_game.join("0008");
    for f in cd::doc_pamt(&n8.join("0.pamt"))? {
        let ten = f.ten.strip_prefix("bin").unwrap_or(&f.ten);
        if BANG.contains(&ten) && (f.duoi == ".staticinfobody" || f.duoi == ".staticinfoheader") {
            ghi(&n8, &f, "", &mut ra)?;
        }
    }
    let n14 = thu_muc_game.join("0014");
    match cd::doc_pamt(&n14.join("0.pamt")) {
        Ok(ds) => {
            for f in ds {
                if f.ten.contains("minigame_rodeo")
                    && [".paseq", ".paseqc", ".pastage"].contains(&f.duoi.as_str())
                {
                    let t = if f.thu_muc.contains("binary__") {
                        "bin_"
                    } else {
                        "goc_"
                    };
                    ghi(&n14, &f, t, &mut ra)?;
                }
            }
        }
        Err(e) => bao(&format!("(bỏ qua kịch bản rodeo: {e})")),
    }
    let n12 = thu_muc_game.join("0012");
    match cd::doc_pamt(&n12.join("0.pamt")) {
        Ok(ds) => {
            for f in ds {
                if (f.ten.contains("rodeominigameview") || f.ten.contains("minigame_rodeo"))
                    && [".html", ".css", ".uibinary", ".xml"].contains(&f.duoi.as_str())
                {
                    ghi(&n12, &f, "ui_", &mut ra)?;
                }
            }
        }
        Err(e) => bao(&format!("(bỏ qua giao diện rodeo: {e})")),
    }
    // bảng rương / biểu tượng bản đồ (làm mod kiểu TreasureSeeker): tìm ở mọi nhóm
    if let Ok(rd) = std::fs::read_dir(thu_muc_game) {
        let mut nhom: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("0.pamt").is_file())
            .collect();
        nhom.sort();
        for n in nhom {
            let Ok(ds) = cd::doc_pamt(&n.join("0.pamt")) else {
                continue;
            };
            for f in ds {
                let co = [
                    "levelgimmicksceneobjectinfo",
                    "uimaptextureinfo",
                    "inventory",
                ]
                .contains(&f.ten.as_str());
                if co
                    && (f.duoi == ".staticinfobody"
                        || f.duoi == ".staticinfoheader"
                        || f.duoi == ".pabgb"
                        || f.duoi == ".pabgh")
                {
                    ghi(&n, &f, "ruong_", &mut ra)?;
                }
            }
        }
    }
    if ra.is_empty() {
        return Err(anyhow!("không thấy bảng thú cưỡi trong nhóm 0008"));
    }
    Ok(ra)
}

pub mod zoom {
    use super::cd;
    use anyhow::{ensure, Result};
    use sha2::{Digest, Sha256};
    use std::fs;
    const STOCK: &str = "6B3B552F45C67447C70A852E850A5F3681E3E7E7A7BFB70B42D19ED784355C86";
    const ENTRY: &str = "ui/xml/gamemain/template/worldmapicon.thtml";
    fn patch(s: &str) -> Result<String> {
        ensure!(
            format!("{:X}", Sha256::digest(s.as_bytes())) == STOCK,
            "Sai mẫu worldmapicon của build 27311695"
        );
        let key = r#"<OverrideByProperty PropertyCondition="!Object !Vehicle !Abyss_Bridge_Gate !Tesla_Coil !Subinner_Map !Item_Visione_Memory_Chip_Boss !Management !Mission !Region_Housing" override-type="merge" changePoint="0.88 0.93 1 1" />"#;
        ensure!(s.matches(key).count() == 1);
        let mut rules = key.replace(
            "!Object",
            "!LevelTreasureBox !LevelTreasureBoxOpened !Object",
        );
        for tag in ["LevelTreasureBox", "LevelTreasureBoxOpened"] {
            rules.push_str(if s.contains("\r\n") { "\r\n" } else { "\n" });
            rules.push_str("\t\t");
            rules.push_str(
                &key.replace("!Object", &format!("{tag} !Object"))
                    .replace("0.88 0.93", "0 0"),
            );
        }
        Ok(s.replace(key, &rules))
    }
    pub fn install(game: &std::path::Path) -> Result<()> {
        let root = game.join("0012");
        let index = cd::doc_pamt(&root.join("0.pamt"))?;
        let f = index
            .iter()
            .find(|f| format!("{}/{}{}", f.thu_muc, f.ten, f.duoi) == ENTRY)
            .ok_or_else(|| anyhow::anyhow!("Thiếu {ENTRY}"))?;
        let data = patch(&String::from_utf8(cd::doc_tep(&root, f)?)?)?;
        let meta = serde_json::json!({
    "format":"crimson_browser_mod_v1","schema_version":1,"kind":"ui_template_loose_mod","game":"Crimson Desert",
    "id":"viet-hoa-chest-zoom-test","title":"Ruong - Zoom Test","name":"Ruong - Zoom Test","author":"Viet Hoa","version":"0.1.0","game_build":"27311695","enabled":true,"priority":2,"files_dir":"files","manager_targets":["universal"],"asset_count":1,"file_count":1,
    "assets":[{"entry_path":ENTRY,"package_group":"0012","stock_sha256":STOCK,"sha256":format!("{:X}",Sha256::digest(data.as_bytes()))}],"conflicts":[ENTRY]});
        let dest = game.join("mods/RuongZoom-27311695");
        ensure!(
            !dest.try_exists()?,
            "Đã có RuongZoom-27311695 trong mods. Không ghi đè."
        );
        fs::create_dir_all(game.join("mods"))?;
        let out = game.join(format!("RuongZoom-stage-{}", std::process::id()));
        fs::create_dir(&out)?;
        let file = out.join("files/0012").join(ENTRY);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, data)?;
        fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&meta)?)?;
        fs::rename(out, dest)?;
        Ok(())
    }

    pub fn disable(game: &std::path::Path) -> Result<()> {
        let dir = game.join("mods/RuongZoom-27311695");
        let m: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
        ensure!(
            m["id"] == "viet-hoa-chest-zoom-test",
            "Không đúng mod thử, giữ nguyên thư mục"
        );
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        fs::rename(dir, game.join(format!("RuongZoom-off-{now}")))?;
        Ok(())
    }
}
