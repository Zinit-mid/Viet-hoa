# -*- coding: utf-8 -*-
"""Trích toàn bộ TextAsset & MonoBehaviour (I2 Localization, Unity Localization, hội thoại)
từ thư mục *_Data của game Unity bằng UnityPy.
Cách dùng: python unity_trich.py <thu_muc_game_hoac_Data> <thu_muc_ra>
In dòng cuối JSON: {"so": <số file TextAsset>, "mono": <số MonoBehaviour có chữ>, "cau": <số câu gom được>}
"""
import csv
import io
import json
import os
import re
import sys

try:
    import UnityPy
except Exception as e:
    print(json.dumps({"err": f"Chưa cài UnityPy: {e}"}), flush=True)
    sys.exit(1)

if len(sys.argv) < 3:
    print(json.dumps({"err": "Thiếu tham số <nguồn> <đích>"}), flush=True)
    sys.exit(1)

nguon = sys.argv[1]
dich = sys.argv[2]
os.makedirs(dich, exist_ok=True)

# nếu người dùng truyền thư mục gốc game, tự tìm thư mục *_Data
muc_tieu = nguon
if os.path.isdir(nguon):
    for ten in os.listdir(nguon):
        p = os.path.join(nguon, ten)
        if os.path.isdir(p) and ten.lower().endswith("_data"):
            muc_tieu = p
            break

RE_KY_TU_LA = re.compile(r"^[0-9\s\W_]+$")
RE_MA_HEX = re.compile(r"^(?:0x)?[0-9a-fA-F]{6,}$")
RE_DUONG_DAN = re.compile(r"^(?:[A-Za-z]:\\|/|Assets/|Resources/|Prefabs/|Audio/|Sprites/|Textures/|Shaders/)")
KHOA_CHU = {
    "text", "m_text", "dialogue", "dialog", "description", "desc", "title",
    "message", "msg", "subtitle", "subtitles", "content", "localized",
    "m_localized", "en", "english", "line", "lines", "sentence", "caption",
    "tooltip", "hint", "prompt", "label", "body", "summary", "lore", "quote",
    "speech", "utterance", "story", "quest", "objective", "speaker", "name",
}


def hop_le_cau(s: str) -> bool:
    s = s.strip()
    if len(s) < 2 or len(s) > 4000:
        return False
    if "\x00" in s:
        return False
    if RE_KY_TU_LA.match(s) or RE_MA_HEX.match(s) or RE_DUONG_DAN.match(s):
        return False
    # loại định danh kiểu CamelCase/snake_case không có khoảng trắng và quá dài hoặc có gạch dưới
    if " " not in s and ("_" in s or "/" in s or "\\" in s or "." in s):
        return False
    if not any(c.isalpha() for c in s):
        return False
    return True


def them_cau(tap: list, da: set, s: str):
    if not isinstance(s, str):
        return
    t = s.strip()
    if hop_le_cau(t) and t not in da:
        da.add(t)
        tap.append(t)


def quet_json_obj(obj, tap: list, da: set, sau: int = 0):
    if sau > 10:
        return
    if isinstance(obj, str):
        # chỉ nhận chuỗi có dấu cách hoặc >= 3 chữ cái khi ở lá json
        if (" " in obj.strip() or len(obj.strip()) >= 4):
            them_cau(tap, da, obj)
    elif isinstance(obj, list):
        for x in obj:
            quet_json_obj(x, tap, da, sau + 1)
    elif isinstance(obj, dict):
        for k, v in obj.items():
            kl = str(k).lower()
            if isinstance(v, str):
                if kl in KHOA_CHU or " " in v.strip():
                    them_cau(tap, da, v)
            else:
                quet_json_obj(v, tap, da, sau + 1)


def quet_monobehaviour_tree(tree, tap: list, da: set) -> bool:
    truoc = len(tap)
    if not isinstance(tree, dict):
        return False

    # 1. I2 Localization: mSource.mTerms[*].Languages
    src = tree.get("mSource")
    if isinstance(src, dict) and isinstance(src.get("mTerms"), list):
        for term in src["mTerms"]:
            if isinstance(term, dict):
                langs = term.get("Languages")
                if isinstance(langs, list) and langs:
                    # ưu tiên ngôn ngữ đầu tiên (thường là English)
                    if isinstance(langs[0], str):
                        them_cau(tap, da, langs[0])
        if len(tap) > truoc:
            return True

    # 2. Unity Localization StringTable: m_TableData[*].m_Localized
    tdata = tree.get("m_TableData")
    if isinstance(tdata, list):
        for entry in tdata:
            if isinstance(entry, dict) and isinstance(entry.get("m_Localized"), str):
                them_cau(tap, da, entry["m_Localized"])
        if len(tap) > truoc:
            return True

    # 3. Quét tổng quát các khóa văn bản/hội thoại trong MonoBehaviour
    def duyet(node, sau: int = 0):
        if sau > 8:
            return
        if isinstance(node, dict):
            for k, v in node.items():
                kl = str(k).lower()
                if kl in ("m_script", "m_gameobject", "m_enabled", "m_fileid", "m_pathid"):
                    continue
                if isinstance(v, str):
                    if kl in KHOA_CHU or (" " in v.strip() and len(v.strip()) >= 8):
                        them_cau(tap, da, v)
                elif isinstance(v, list):
                    if kl in KHOA_CHU:
                        for x in v:
                            if isinstance(x, str):
                                them_cau(tap, da, x)
                            else:
                                duyet(x, sau + 1)
                    else:
                        for x in v:
                            if isinstance(x, (dict, list)):
                                duyet(x, sau + 1)
                elif isinstance(v, dict):
                    duyet(v, sau + 1)
        elif isinstance(node, list):
            for x in node:
                if isinstance(x, (dict, list)):
                    duyet(x, sau + 1)

    duyet(tree, 0)
    return len(tap) > truoc


def trich_cau_tu_textasset(ten: str, txt: str, tap: list, da: set):
    tl = ten.lower()
    s = txt.lstrip("\ufeff \t\r\n")
    if tl.endswith(".json") or s.startswith(("{", "[")):
        try:
            obj = json.loads(s)
            quet_json_obj(obj, tap, da)
            return
        except Exception:
            pass
    if tl.endswith(".csv"):
        try:
            for row in csv.reader(io.StringIO(s)):
                for cell in row:
                    if " " in cell.strip():
                        them_cau(tap, da, cell)
            return
        except Exception:
            pass
    # dạng key=value hoặc dòng hội thoại
    for line in s.splitlines():
        line = line.strip()
        if not line or line.startswith(("#", "//", ";")):
            continue
        if "=" in line and not line.startswith("<"):
            _, val = line.split("=", 1)
            if " " in val.strip():
                them_cau(tap, da, val)
        elif " " in line and len(line) >= 6:
            them_cau(tap, da, line)


so_file = 0
so_mono = 0
da_ten = set()
cac_cau = []
da_cau = set()

env = UnityPy.load(muc_tieu)
for obj in env.objects:
    loai = obj.type.name
    if loai == "TextAsset":
        try:
            data = obj.read()
            raw = getattr(data, "m_Script", None)
            if raw is None:
                raw = getattr(data, "script", b"")
            if isinstance(raw, str):
                b = raw.encode("utf-8", errors="ignore")
            else:
                b = bytes(raw)
            if len(b) < 8 or b"\x00" in b[:256]:
                continue
            txt = b.decode("utf-8", errors="strict")
            if not any(c.isalpha() for c in txt):
                continue
            ten = getattr(data, "m_Name", None) or getattr(data, "name", None) or f"text_{so_file}"
            ten = re.sub(r'[<>:"/\\|?*\x00-\x1f]+', "_", str(ten)).strip() or f"text_{so_file}"
            duoi = ".json" if txt.lstrip().startswith(("{", "[")) else ".txt"
            if not ten.lower().endswith((".txt", ".json", ".csv", ".xml", ".yaml", ".yml", ".ini", ".po")):
                ten += duoi
            goc_ten = ten
            k = 1
            while ten.lower() in da_ten:
                stem, ext = os.path.splitext(goc_ten)
                ten = f"{stem}_{k}{ext}"
                k += 1
            da_ten.add(ten.lower())
            with open(os.path.join(dich, ten), "wb") as f:
                f.write(b)
            trich_cau_tu_textasset(ten, txt, cac_cau, da_cau)
            so_file += 1
        except Exception:
            continue
    elif loai == "MonoBehaviour":
        try:
            if obj.serialized_type and obj.serialized_type.nodes:
                tree = obj.read_typetree()
                if quet_monobehaviour_tree(tree, cac_cau, da_cau):
                    so_mono += 1
        except Exception:
            continue

# Ghi toàn bộ câu gom được ra _tat_ca_cau.json để app nạp thẳng vào bộ nhớ dịch XUnity
with open(os.path.join(dich, "_tat_ca_cau.json"), "w", encoding="utf-8") as f:
    json.dump(cac_cau, f, ensure_ascii=False, indent=2)

print(json.dumps({"so": so_file, "mono": so_mono, "cau": len(cac_cau)}), flush=True)
