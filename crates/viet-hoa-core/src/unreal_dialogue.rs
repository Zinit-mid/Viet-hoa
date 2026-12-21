//! Phân tích `.uasset` + `.uexp` Unreal Engine 4 (UE 4.12–4.27) để nối tên SoundWave
//! (qua bảng Import `FPackageIndex = -(idx + 1)`) với khóa GUID 32 ký tự trong `Game.locres`.
//!
//! Hoạt động cho các game UE4 lưu lời thoại trong EventTree / DialogueWave / DataTable
//! (vd *Remnant: From the Ashes* `VO_ET_*`), nơi file SoundWave `.uexp` chỉ chứa âm thanh
//! còn phụ đề nằm ở asset hội thoại tham chiếu tới SoundWave đó.

use std::collections::{HashMap, HashSet};

const UASSET_MAGIC: u32 = 0x9E2A_83C1;

struct Doc<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Doc<'a> {
    fn i32(&mut self) -> Option<i32> {
        let s = self.b.get(self.p..self.p + 4)?;
        self.p += 4;
        Some(i32::from_le_bytes(s.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        let s = self.b.get(self.p..self.p + 4)?;
        self.p += 4;
        Some(u32::from_le_bytes(s.try_into().ok()?))
    }

    fn fstr(&mut self) -> Option<String> {
        let n = self.i32()?;
        if n == 0 {
            return Some(String::new());
        }
        if n > 0 {
            let len = n as usize;
            if len > 65_536 {
                return None;
            }
            let s = self.b.get(self.p..self.p + len)?;
            self.p += len;
            let trimmed = s.strip_suffix(&[0]).unwrap_or(s);
            Some(String::from_utf8_lossy(trimmed).into_owned())
        } else {
            let chars = (-n) as usize;
            if chars > 32_768 {
                return None;
            }
            let bytes = self.b.get(self.p..self.p + chars * 2)?;
            self.p += chars * 2;
            let u16s: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let s = String::from_utf16_lossy(&u16s);
            Some(s.trim_end_matches('\0').to_string())
        }
    }
}

fn doc_bang_ten(uasset: &[u8], offset: usize, count: usize, co_hash: bool) -> Option<Vec<String>> {
    let mut r = Doc {
        b: uasset,
        p: offset,
    };
    let mut ra = Vec::with_capacity(count);
    for _ in 0..count {
        let s = r.fstr()?;
        if co_hash {
            let _hash = r.u32()?;
        }
        ra.push(s);
    }
    Some(ra)
}

fn doc_imports(
    uasset: &[u8],
    offset: usize,
    count: usize,
    so_ten: usize,
) -> Option<Vec<(i32, usize)>> {
    if count == 0 || count > 50_000 {
        return None;
    }
    let end = offset.checked_add(count.checked_mul(28)?)?;
    if end > uasset.len() {
        return None;
    }
    let mut r = Doc {
        b: uasset,
        p: offset,
    };
    let mut ra = Vec::with_capacity(count);
    for idx in 0..count {
        let class_pkg = r.i32()?;
        let _class_pkg_num = r.i32()?;
        let class_name = r.i32()?;
        let _class_name_num = r.i32()?;
        let _outer = r.i32()?;
        let obj_name = r.i32()?;
        let _obj_name_num = r.i32()?;
        if class_pkg < 0
            || class_name < 0
            || obj_name < 0
            || (class_pkg as usize) >= so_ten
            || (class_name as usize) >= so_ten
            || (obj_name as usize) >= so_ten
        {
            return None;
        }
        ra.push((-(idx as i32 + 1), obj_name as usize));
    }
    Some(ra)
}

fn ten_stem_tu_fname(s: &str) -> String {
    let cuoi = s.rsplit(['/', '\\', '.']).next().unwrap_or(s);
    cuoi.to_lowercase()
}

/// Đọc bảng FName từ `.uasset` và trả về `(danh_sách_tên, vị_trí_sau_NameOffset)`.
fn doc_ten_uasset(uasset: &[u8]) -> Option<(Vec<String>, usize)> {
    let mut r = Doc { b: uasset, p: 0 };
    if r.u32() != Some(UASSET_MAGIC) {
        return None;
    }
    let legacy_ver = r.i32()?;
    if legacy_ver != -4 {
        r.i32()?;
    }
    let ue4_ver = r.i32()?;
    r.i32()?; // Licensee
    if legacy_ver <= -2 {
        let cv_count = r.i32()?;
        if !(0..=1024).contains(&cv_count) {
            return None;
        }
        let skip = (cv_count as usize) * 20;
        if r.p + skip > uasset.len() {
            return None;
        }
        r.p += skip;
    }
    let _total_header_size = r.i32()?;
    r.fstr()?; // FolderName
    let _pkg_flags = r.u32()?;
    let (name_count, name_offset) = (r.i32()?, r.i32()?);
    if name_count <= 0 || name_count > 200_000 || name_offset <= 0 {
        return None;
    }
    let name_count = name_count as usize;
    let name_offset = name_offset as usize;
    let co_hash = ue4_ver == 0 || ue4_ver >= 504;
    let names = doc_bang_ten(uasset, name_offset, name_count, co_hash)
        .or_else(|| doc_bang_ten(uasset, name_offset, name_count, !co_hash))?;
    Some((names, r.p))
}

/// Đọc bảng FName và các Import khớp với `clip_stems` (tên file âm thanh không đuôi, chữ thường)
/// từ header `.uasset`. Trả về danh sách `(FPackageIndex âm, tên_stem_chữ_thường)` —
/// cũng trả về `(name_idx >= 0, stem)` nếu chỉ khớp qua FName (SoftObjectProperty).
pub fn tim_import_am_thanh(
    uasset: &[u8],
    clip_stems: &HashSet<String>,
) -> Vec<(i32, String)> {
    let Some((names, pos_sau_name)) = doc_ten_uasset(uasset) else {
        return Vec::new();
    };

    // Tìm các FName khớp với clip_stems (kể cả đường dẫn mềm /Game/.../VO_ET_...VO_ET_...)
    let mut khop_fname: Vec<(i32, String)> = Vec::new();
    for (idx, n) in names.iter().enumerate() {
        let st = ten_stem_tu_fname(n);
        if clip_stems.contains(&st) {
            khop_fname.push((idx as i32, st));
        }
    }
    if khop_fname.is_empty() {
        return Vec::new();
    }

    // Dò vị trí (ImportCount, ImportOffset) theo các biến thể UE4 header (có / không có LocalizationId & GatherableTextData)
    let mut thu_vi_tri: Vec<usize> = Vec::new();
    thu_vi_tri.push(pos_sau_name + 16);
    thu_vi_tri.push(pos_sau_name + 8);
    {
        let mut r_loc = Doc {
            b: uasset,
            p: pos_sau_name,
        };
        if r_loc.fstr().is_some() {
            thu_vi_tri.push(r_loc.p + 16);
            thu_vi_tri.push(r_loc.p + 8);
        }
    }

    let mut ra = Vec::new();
    for pos in thu_vi_tri {
        let mut ri = Doc { b: uasset, p: pos };
        let (Some(ic), Some(io)) = (ri.i32(), ri.i32()) else {
            continue;
        };
        if ic > 0 && io > 0 {
            if let Some(imports) = doc_imports(uasset, io as usize, ic as usize, names.len()) {
                for (neg_idx, obj_name_idx) in imports {
                    let st = ten_stem_tu_fname(&names[obj_name_idx]);
                    if clip_stems.contains(&st) {
                        ra.push((neg_idx, st));
                    }
                }
                break;
            }
        }
    }

    // Gộp thêm các tham chiếu FName (cho SoftObjectProperty / FSoftObjectPath)
    ra.extend(khop_fname);
    ra
}

/// Tìm mọi vị trí xuất hiện của GUID 32 ký tự hex trong `uexp` có mặt trong `khoa_guid`.
fn tim_tat_ca_guid<'a>(
    uexp: &[u8],
    khoa_guid: &'a HashMap<String, String>,
) -> Vec<(usize, &'a str)> {
    let mut ra = Vec::new();
    if uexp.len() < 32 {
        return ra;
    }
    let mut i = 0usize;
    while i + 32 <= uexp.len() {
        if uexp[i].is_ascii_hexdigit() {
            let mut j = i;
            while j < uexp.len() && uexp[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j - i == 32 {
                if let Ok(s) = std::str::from_utf8(&uexp[i..j]) {
                    if let Some(en) = khoa_guid.get(&s.to_ascii_uppercase()) {
                        ra.push((i, en.as_str()));
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    ra
}

/// Khớp các SoundWave được tham chiếu trong `.uasset` (cả ImportTable lẫn SoftObjectProperty/FName)
/// với câu thoại `Game.locres` (GUID 32 ký tự) nằm cạnh nhau trong cùng node/struct của `.uexp`.
/// Trả về danh sách `(tên_stem_chữ_thường, câu_tiếng_Anh)`.
pub fn khop_uasset_uexp(
    uasset: &[u8],
    uexp: &[u8],
    clip_stems: &HashSet<String>,
    khoa_guid: &HashMap<String, String>,
) -> Vec<(String, String)> {
    if uasset.len() < 64 || uexp.len() < 32 || clip_stems.is_empty() || khoa_guid.is_empty() {
        return Vec::new();
    }
    let sw_refs = tim_import_am_thanh(uasset, clip_stems);
    if sw_refs.is_empty() {
        return Vec::new();
    }
    let guid_hits = tim_tat_ca_guid(uexp, khoa_guid);
    if guid_hits.is_empty() {
        return Vec::new();
    }

    const CUA_SO: usize = 2048;
    let mut ra = Vec::new();
    let mut da_gan: HashSet<String> = HashSet::new();

    for (ref_idx, stem_low) in sw_refs {
        if da_gan.contains(&stem_low) {
            continue;
        }
        let mut tot_nhat: Option<(usize, &str)> = None;
        if ref_idx < 0 {
            // Hard ObjectProperty: FPackageIndex (4 byte âm)
            let pat = ref_idx.to_le_bytes();
            for (pos, w) in uexp.windows(4).enumerate() {
                if w != pat {
                    continue;
                }
                let uu_tien = if pos > 0 && uexp[pos - 1] == 0 {
                    0usize
                } else {
                    256usize
                };
                let idx = guid_hits.partition_point(|(gp, _)| *gp < pos);
                for cand in [idx.checked_sub(1), Some(idx)].into_iter().flatten() {
                    if let Some(&(gp, en)) = guid_hits.get(cand) {
                        let kc = gp.abs_diff(pos);
                        if kc <= CUA_SO {
                            let diem = kc + uu_tien;
                            if tot_nhat.is_none_or(|(d, _)| diem < d) {
                                tot_nhat = Some((diem, en));
                            }
                        }
                    }
                }
            }
        } else {
            // SoftObjectProperty / FSoftObjectPath / FNameProperty: [FName index (i32), number = 0 (i32)]
            let mut pat8 = [0u8; 8];
            pat8[..4].copy_from_slice(&ref_idx.to_le_bytes());
            for (pos, w) in uexp.windows(8).enumerate() {
                if w != pat8 {
                    continue;
                }
                let idx = guid_hits.partition_point(|(gp, _)| *gp < pos);
                for cand in [idx.checked_sub(1), Some(idx)].into_iter().flatten() {
                    if let Some(&(gp, en)) = guid_hits.get(cand) {
                        let kc = gp.abs_diff(pos);
                        if kc <= CUA_SO && tot_nhat.is_none_or(|(d, _)| kc < d) {
                            tot_nhat = Some((kc, en));
                        }
                    }
                }
            }
        }
        if let Some((_, en)) = tot_nhat {
            da_gan.insert(stem_low.clone());
            ra.push((stem_low, en.to_string()));
        }
    }
    ra
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ghi_fstr(ra: &mut Vec<u8>, s: &str) {
        let len = (s.len() + 1) as i32;
        ra.extend_from_slice(&len.to_le_bytes());
        ra.extend_from_slice(s.as_bytes());
        ra.push(0);
    }

    #[test]
    fn khop_eventtree_uasset_uexp_voi_locres_guid() {
        // Tạo .uasset UE 4.22 giả lập chứa 2 import SoundWave
        let names = [
            "None",
            "/Script/Engine",
            "SoundWave",
            "VO_ET_CharacterSebumNPC_Snow_01",
            "VO_ET_CharacterSebumNPC_Snow_02",
        ];
        let mut ua = Vec::new();
        ua.extend_from_slice(&UASSET_MAGIC.to_le_bytes());
        ua.extend_from_slice(&(-7i32).to_le_bytes()); // LegacyFileVersion
        ua.extend_from_slice(&864i32.to_le_bytes()); // LegacyUE3Version
        ua.extend_from_slice(&517i32.to_le_bytes()); // FileVersionUE4 (4.22)
        ua.extend_from_slice(&0i32.to_le_bytes()); // Licensee
        ua.extend_from_slice(&0i32.to_le_bytes()); // CustomVersions count = 0
        ua.extend_from_slice(&0i32.to_le_bytes()); // TotalHeaderSize placeholder
        ghi_fstr(&mut ua, "None"); // FolderName
        ua.extend_from_slice(&0x8000_0000u32.to_le_bytes()); // PKG_FilterEditorOnly
        ua.extend_from_slice(&(names.len() as i32).to_le_bytes());
        let name_off_pos = ua.len();
        ua.extend_from_slice(&0i32.to_le_bytes()); // NameOffset placeholder
        ua.extend_from_slice(&0i32.to_le_bytes()); // GatherableTextDataCount
        ua.extend_from_slice(&0i32.to_le_bytes()); // GatherableTextDataOffset
        ua.extend_from_slice(&0i32.to_le_bytes()); // ExportCount
        ua.extend_from_slice(&0i32.to_le_bytes()); // ExportOffset
        ua.extend_from_slice(&2i32.to_le_bytes()); // ImportCount = 2
        let import_off_pos = ua.len();
        ua.extend_from_slice(&0i32.to_le_bytes()); // ImportOffset placeholder

        let name_off = ua.len() as i32;
        ua[name_off_pos..name_off_pos + 4].copy_from_slice(&name_off.to_le_bytes());
        for n in &names {
            ghi_fstr(&mut ua, n);
            ua.extend_from_slice(&0u32.to_le_bytes()); // hashes
        }

        let import_off = ua.len() as i32;
        ua[import_off_pos..import_off_pos + 4].copy_from_slice(&import_off.to_le_bytes());
        // Import 0 (-1): VO_ET_CharacterSebumNPC_Snow_01 (name idx 3)
        for obj_idx in [3i32, 4i32] {
            ua.extend_from_slice(&1i32.to_le_bytes()); // ClassPackage = /Script/Engine
            ua.extend_from_slice(&0i32.to_le_bytes());
            ua.extend_from_slice(&2i32.to_le_bytes()); // ClassName = SoundWave
            ua.extend_from_slice(&0i32.to_le_bytes());
            ua.extend_from_slice(&0i32.to_le_bytes()); // OuterIndex
            ua.extend_from_slice(&obj_idx.to_le_bytes()); // ObjectName
            ua.extend_from_slice(&0i32.to_le_bytes());
        }

        // Tạo .uexp chứa 2 node EventTreeNode_Dialog cách xa nhau > 3000 byte
        let mut uexp = Vec::new();
        uexp.extend_from_slice(&[0u8; 32]);
        uexp.push(0); // HasPropertyGuid = 0
        uexp.extend_from_slice(&(-1i32).to_le_bytes()); // import -1
        uexp.extend_from_slice(&[0u8; 24]);
        ghi_fstr(&mut uexp, "11112222333344445555666677778888");
        uexp.extend_from_slice(&[0u8; 3000]);
        uexp.push(0);
        uexp.extend_from_slice(&(-2i32).to_le_bytes()); // import -2
        uexp.extend_from_slice(&[0u8; 24]);
        ghi_fstr(&mut uexp, "AAAABBBBCCCCDDDDEEEEFFFF00001111");

        let stems: HashSet<String> = [
            "vo_et_charactersebumnpc_snow_01".to_string(),
            "vo_et_charactersebumnpc_snow_02".to_string(),
        ]
        .into_iter()
        .collect();
        let guids: HashMap<String, String> = [
            (
                "11112222333344445555666677778888".to_string(),
                "Watch out, the Root is coming!".to_string(),
            ),
            (
                "AAAABBBBCCCCDDDDEEEEFFFF00001111".to_string(),
                "Stay close to the Ward.".to_string(),
            ),
        ]
        .into_iter()
        .collect();

        let kq = khop_uasset_uexp(&ua, &uexp, &stems, &guids);
        assert_eq!(kq.len(), 2);
        assert!(kq.contains(&(
            "vo_et_charactersebumnpc_snow_01".to_string(),
            "Watch out, the Root is coming!".to_string()
        )));
        assert!(kq.contains(&(
            "vo_et_charactersebumnpc_snow_02".to_string(),
            "Stay close to the Ward.".to_string()
        )));
    }
}
