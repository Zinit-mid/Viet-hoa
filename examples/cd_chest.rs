//! cargo run --example cd_chest -- "G:\SteamLibrary\steamapps\common\Crimson Desert"
//! Creates a standalone experimental folder in the working directory. Never mounts it.
#[allow(dead_code)]
#[path = "../src/viet_hoa/cd_dinh_dang.rs"]
mod cd;
use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};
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
fn main() -> Result<()> {
    let root = PathBuf::from(std::env::args_os().nth(1).expect("Thiếu thư mục game")).join("0012");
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
    let out = PathBuf::from("RuongZoom-27311695");
    fs::create_dir(&out)?;
    let file = out.join("files/0012").join(ENTRY);
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(file, data)?;
    fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&meta)?)?;
    Ok(())
}

