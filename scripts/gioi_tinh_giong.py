# Nghe giong tung cau thoai, in xac suat "nu" (ECAPA + hoi quy logistic cua moorlee/gender-voice-classifier-ecapa).
# Dung: python -I gioi_tinh_giong.py viec.json   -> in dong "P <so cau> <p_nu>"
# Thieu thu vien -> in "THIEU <ten>" va thoat ma 5 (app se tu cai roi chay lai).
import json
import os
import sys


def main():
    cfg = json.load(open(sys.argv[1], encoding="utf-8"))
    for d in cfg.get("dll", []):
        if os.path.isdir(d):
            try:
                os.add_dll_directory(d)
            except Exception:
                pass
    try:
        import numpy as np
        import torch
        from joblib.numpy_pickle import NumpyUnpickler
        from huggingface_hub import hf_hub_download
        from speechbrain.inference.speaker import EncoderClassifier
    except ImportError as e:
        print("THIEU", getattr(e, "name", None) or str(e))
        sys.exit(5)

    # Chi cho nap dung cac lop scaler / logreg + kieu mang so; thu khac la tu choi (file pickle cua nguoi khac).
    CHO_PHEP = {
        ("sklearn.preprocessing._data", "StandardScaler"),
        ("sklearn.linear_model._logistic", "LogisticRegression"),
        ("numpy", "dtype"),
        ("numpy", "ndarray"),
        ("numpy.core.multiarray", "_reconstruct"),
        ("numpy.core.multiarray", "scalar"),
        ("numpy._core.multiarray", "_reconstruct"),
        ("numpy._core.multiarray", "scalar"),
        ("joblib.numpy_pickle", "NumpyArrayWrapper"),
        ("collections", "OrderedDict"),
        ("builtins", "set"),
        ("builtins", "frozenset"),
        ("builtins", "tuple"),
        ("builtins", "list"),
        ("builtins", "dict"),
    }

    class NapAnToan(NumpyUnpickler):
        def find_class(self, module, name):
            if (module, name) in CHO_PHEP:
                return super().find_class(module, name)
            raise ValueError("mo hinh co thanh phan la, khong nap: %s.%s" % (module, name))

    def nap(p):
        with open(p, "rb") as f:
            return NapAnToan(p, f, True).load()

    cache = cfg["cache"]
    os.makedirs(cache, exist_ok=True)
    rev = cfg["rev"]
    repo = "moorlee/gender-voice-classifier-ecapa"
    scaler = nap(hf_hub_download(repo, "scaler.pkl", revision=rev, cache_dir=cache))
    clf = nap(hf_hub_download(repo, "logreg.pkl", revision=rev, cache_dir=cache))
    cls = [int(x) for x in getattr(clf, "classes_", [])]
    if cls != [0, 1]:
        print("thu tu lop la, khong chac cot nu:", cls)
        sys.exit(6)

    ecapa = EncoderClassifier.from_hparams(
        source="speechbrain/spkrec-ecapa-voxceleb",
        savedir=os.path.join(cache, "ecapa"),
        run_opts={"device": "cpu"},
    )

    sr = 16000
    am = np.fromfile(cfg["raw"], dtype=np.int16).astype(np.float32) / 32768.0
    doan = cfg["doan"]
    ngan = float(cfg.get("ngan_nhat", 1.0))
    tran = 12 * sr
    n = len(doan)
    for i, (a, b) in enumerate(doan):
        if b - a < ngan:
            continue
        x = am[int(max(a, 0) * sr): int(b * sr)]
        if len(x) < int(ngan * sr):
            continue
        if len(x) > tran:  # lay doan giua
            s = (len(x) - tran) // 2
            x = x[s: s + tran]
        with torch.no_grad():
            e = ecapa.encode_batch(torch.from_numpy(x).unsqueeze(0)).squeeze().cpu().numpy()
        e = e.reshape(1, -1)
        p = float(clf.predict_proba(scaler.transform(e))[0, 1])
        print("P", i, "%.4f" % p, flush=True)
        if i % 20 == 0:
            print("TIEN", i, n, flush=True)


main()
