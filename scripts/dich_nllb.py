# Dich offline da ngon ngu NLLB-200 distilled 600M (CTranslate2 int8, CPU). App Viet Hoa chay file nay bang Python rieng.
# Giao thuc: moi dong stdin = {"src": "zho_Hans", "cau": [...]}; moi dong stdout = mang JSON ban dich tieng Viet.
import json, os, sys

sys.stdout.reconfigure(encoding="utf-8")
sys.stdin.reconfigure(encoding="utf-8")
import ctranslate2
import sentencepiece as spm

d = sys.argv[1]
tr = ctranslate2.Translator(d, device="cpu", compute_type="int8",
                            intra_threads=min(6, os.cpu_count() or 4))
sp = spm.SentencePieceProcessor(model_file=os.path.join(d, "sentencepiece.bpe.model"))
print("SAN_SANG", flush=True)
for dong in sys.stdin:
    try:
        v = json.loads(dong.lstrip("﻿"))
        src, cau = v["src"], v["cau"]
        tok = [[src] + sp.encode(c, out_type=str) + ["</s>"] for c in cau]
        kq = tr.translate_batch(tok, target_prefix=[["vie_Latn"]] * len(tok),
                                beam_size=3, max_decoding_length=256)
        ra = []
        for k in kq:
            h = k.hypotheses[0]
            if h and h[0] == "vie_Latn":
                h = h[1:]
            ra.append(sp.decode(h))
    except Exception as e:  # tra ve loi de app chuyen sang Google
        ra = {"loi": str(e)}
    print(json.dumps(ra, ensure_ascii=False), flush=True)
