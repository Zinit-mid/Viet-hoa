# -*- coding: utf-8 -*-
"""Tiến trình nền RapidOCR (ONNX) cho tính năng Dịch màn hình của Việt Hóa.
Đọc từng dòng JSON từ stdin: {"w": W, "h": H, "path": "<file raw BGRA>"}
Trả từng dòng JSON trên stdout: [{"chu": "...", "hop": [x, y, w, h], "cao_dong": h}, ...]
"""
import json
import sys

try:
    import numpy as np
except Exception as e:
    print(json.dumps({"err": f"Thiếu numpy: {e}"}), flush=True)
    sys.exit(1)

engine = None
try:
    from rapidocr_onnxruntime import RapidOCR
    engine = RapidOCR()
except Exception:
    try:
        from rapidocr import RapidOCR
        engine = RapidOCR()
    except Exception as e:
        print(json.dumps({"err": f"Chưa cài rapidocr-onnxruntime: {e}"}), flush=True)
        sys.exit(1)

print(json.dumps({"ok": True}), flush=True)

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
        w = int(req["w"])
        h = int(req["h"])
        raw = np.fromfile(req["path"], dtype=np.uint8)
        if raw.size != w * h * 4:
            print(json.dumps([]), flush=True)
            continue
        bgr = raw.reshape((h, w, 4))[:, :, :3].copy()
        res = engine(bgr)
        # rapidocr_onnxruntime trả (result_list, elapse); rapidocr v2 trả đối tượng có .boxes/.txts
        items = []
        if isinstance(res, tuple):
            rows = res[0] or []
            for row in rows:
                box, txt = row[0], row[1]
                xs = [p[0] for p in box]
                ys = [p[1] for p in box]
                x0, y0, x1, y1 = int(min(xs)), int(min(ys)), int(max(xs)), int(max(ys))
                items.append({
                    "chu": str(txt),
                    "hop": [x0, y0, max(1, x1 - x0), max(1, y1 - y0)],
                    "cao_dong": max(1, y1 - y0),
                })
        elif hasattr(res, "boxes") and res.boxes is not None and res.txts is not None:
            for box, txt in zip(res.boxes, res.txts):
                xs = [p[0] for p in box]
                ys = [p[1] for p in box]
                x0, y0, x1, y1 = int(min(xs)), int(min(ys)), int(max(xs)), int(max(ys))
                items.append({
                    "chu": str(txt),
                    "hop": [x0, y0, max(1, x1 - x0), max(1, y1 - y0)],
                    "cao_dong": max(1, y1 - y0),
                })
        print(json.dumps(items, ensure_ascii=False), flush=True)
    except Exception:
        print(json.dumps([]), flush=True)
