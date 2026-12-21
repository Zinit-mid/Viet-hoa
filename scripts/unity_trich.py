# -*- coding: utf-8 -*-
"""Trích toàn bộ TextAsset chữ (UTF-8) từ thư mục *_Data của game Unity bằng UnityPy.
Cách dùng: python unity_trich.py <thu_muc_game_hoac_Data> <thu_muc_ra>
In dòng cuối JSON: {"so": <số file đã trích>}
"""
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

so = 0
da_ten = set()
env = UnityPy.load(muc_tieu)
for obj in env.objects:
    if obj.type.name != "TextAsset":
        continue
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
        ten = getattr(data, "m_Name", None) or getattr(data, "name", None) or f"text_{so}"
        ten = re.sub(r'[<>:"/\\|?*\x00-\x1f]+', "_", str(ten)).strip() or f"text_{so}"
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
        so += 1
    except Exception:
        continue

print(json.dumps({"so": so}), flush=True)
