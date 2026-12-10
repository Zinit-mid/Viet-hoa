# Train giong VieNeu-TTS v3 Turbo bang LoRA (chay bang Python cua VieNeu).
# Doc argv[1] = viec.json:
#   che_do = "train"   : prepare_dataset -> train_lora (--merge) -> make_voice
#   che_do = "doc_thu" : doc 1 cau thu bang model merged -> ra file WAV
# In ra stdout: BUOC <mo ta> / XONG a b / LOG <dong> / HET
import json, os, re, subprocess, sys
from pathlib import Path

viec = json.load(open(sys.argv[1], encoding="utf-8"))
che_do = viec.get("che_do", "train")

if che_do == "doc_thu":
    import numpy as np
    import soundfile as sf
    from vieneu import Vieneu

    tts = Vieneu(
        mode="v3turbo",
        backbone_repo=viec["backbone"],
        device="cuda" if viec.get("gpu", True) else "cpu",
    )
    w = tts.infer(viec["cau"], voice=viec.get("ten") or None)
    w = np.nan_to_num(np.asarray(w, dtype=np.float32).reshape(-1))
    ra = viec["ra"]
    os.makedirs(os.path.dirname(ra), exist_ok=True)
    sf.write(ra + ".tam", w, 48000, subtype="PCM_16", format="WAV")
    os.replace(ra + ".tam", ra)
    print("HET", flush=True)
    sys.exit(0)


def chay_con(cmd, cwd, xu_ly_dong=None):
    env = os.environ.copy()
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONUTF8"] = "1"
    env["PYTHONUNBUFFERED"] = "1"
    p = subprocess.Popen(
        cmd,
        cwd=cwd,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    cuoi = []
    assert p.stdout is not None
    for raw in p.stdout:
        d = raw.rstrip("\r\n")
        if not d:
            continue
        cuoi.append(d)
        if len(cuoi) > 12:
            cuoi.pop(0)
        if xu_ly_dong:
            xu_ly_dong(d)
        else:
            print("LOG", d, flush=True)
    rc = p.wait()
    if rc != 0:
        raise RuntimeError(f"Lenh that bai (ma {rc}):\n" + "\n".join(cuoi[-6:]))


py = sys.executable
ft_dir = Path(viec["finetune_dir"]).resolve()
goc_dir = Path(viec["goc_dir"]).resolve()
dataset_dir = Path(viec["dataset_dir"]).resolve()
out_dir = Path(viec["out_dir"]).resolve()
merged_dir = out_dir / "merged"
parquet = dataset_dir / "train.parquet"

# 1. Chuan bi dataset -> train.parquet (bo qua neu da co va khong ep lam lai)
if viec.get("lam_lai_parquet", False) or not parquet.is_file():
    print("BUOC 1/3: Đang mã hóa audio & trích đặc trưng giọng...", flush=True)
    chay_con(
        [
            py,
            str(ft_dir / "prepare_dataset.py"),
            "--dataset-dir",
            str(dataset_dir),
        ],
        cwd=str(goc_dir),
    )

# 2. Train LoRA + merge model
print("BUOC 2/3: Đang train LoRA trên GPU...", flush=True)
re_step = re.compile(r"step\s+(\d+)/(\d+)\s+loss\s+([0-9.]+).*?acc_cb0\s+([0-9.]+)")


def theo_doi_train(d):
    m = re_step.search(d)
    if m:
        print(f"XONG {m.group(1)} {m.group(2)}", flush=True)
        print(
            f"LOG Bước {m.group(1)}/{m.group(2)} • loss {m.group(3)} • acc_cb0 {m.group(4)}",
            flush=True,
        )
    elif d.startswith("[eval]") or "train rows" in d or "merged model" in d:
        print("LOG", d, flush=True)


epochs = str(viec.get("epochs", 3))
rank = str(viec.get("rank", 16))
alpha = str(viec.get("alpha", int(rank) * 2))
run_name = viec.get("run_name", "voice")
cmd_train = [
    py,
    str(ft_dir / "train_lora.py"),
    "--data",
    str(parquet),
    "--run",
    run_name,
    "--output-dir",
    str(out_dir.parent),
    "--epochs",
    epochs,
    "--r",
    rank,
    "--alpha",
    alpha,
    "--merge",
]
if viec.get("train_sau", False):
    cmd_train.extend(["--target", "all"])
if viec.get("grad_checkpoint", False):
    cmd_train.append("--grad-checkpoint")

chay_con(cmd_train, cwd=str(goc_dir), xu_ly_dong=theo_doi_train)

# 3. Dong goi giong (voices_v3_turbo.json) vao thu muc merged
print("BUOC 3/3: Đang đóng gói giọng vào model...", flush=True)
ref_audio = Path(viec["ref_audio"]).resolve()
cmd_voice = [
    py,
    str(ft_dir / "make_voice.py"),
    "--audio",
    str(ref_audio),
    "--name",
    viec["ten"],
    "--description",
    viec.get("mo_ta", "Giọng thuyết minh đã train"),
    "--gender",
    viec.get("gioi_tinh", ""),
    "--out",
    str(merged_dir),
    "--default",
]
chay_con(cmd_voice, cwd=str(goc_dir))
print("HET", flush=True)
