# Tách tiếng phim thành GIỌNG NÓI và NHẠC NỀN / TIẾNG ĐỘNG bằng mô hình UVR-MDX-NET-Voc_FT (ONNX).
# Cách chạy mô hình (STFT n_fft 7680, hop 1024, dim_f 3072, đoạn 256 khung, chồng 25 %, bù 1.021)
# chuyển từ python-audio-separator (github.com/nomadkaraoke/python-audio-separator, MIT,
# audio_separator/separator/architectures/mdx_separator.py + uvr_lib_v5/stft.py), rút gọn còn numpy
# (STFT viết lại theo torch.stft center=True, cửa sổ Hann tuần hoàn) + onnxruntime. Mô hình tải từ kho công khai của UVR (TRvlvr/model_repo), kiểm SHA-256.
#
# Dùng: python -I tach_giong.py viec.json
#   viec.json = {"vao": wav 44,1 kHz stereo 16 bit, "giong": wav ra, "nen": wav ra, "mo_hinh": thư mục mô hình}
# In "TIEN <đã> <tổng>" để báo tiến độ, "GPU <tên>" hoặc "CPU". Mã thoát 5 = thiếu thư viện.
import hashlib
import json
import os
import sys
import urllib.request
import wave

try:
    import numpy as np
    import onnxruntime as ort
except Exception as e:  # thiếu thư viện → app cài rồi chạy lại
    print("THIEU", e, flush=True)
    sys.exit(5)

TEN = "UVR-MDX-NET-Voc_FT.onnx"
URL = "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/" + TEN
SHA = "534b2070fcc7df514b13ef660dc8cbb328679c2374d04354a5c42bb14ecce111"
N_FFT, HOP, DIM_F, DIM_T, BU = 7680, 1024, 3072, 256, 1.021
SR = 44100
KHOI = SR * 120  # xử lý từng 2 phút cho đỡ tốn RAM
LE = SR * 2  # mỗi khối đọc thêm 2 giây hai bên rồi cắt bỏ (tránh vết nối)


def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def lay_mo_hinh(thu):
    os.makedirs(thu, exist_ok=True)
    p = os.path.join(thu, TEN)
    if os.path.isfile(p) and sha256(p) == SHA:
        return p
    print("TAI mo hinh", flush=True)
    tam = p + ".tam"
    urllib.request.urlretrieve(URL, tam)
    if sha256(tam) != SHA:
        os.remove(tam)
        raise RuntimeError("mô hình tải về sai mã kiểm tra")
    os.replace(tam, p)
    return p


def phien(p):
    try:
        import torch  # noqa: F401  (có torch CUDA thì onnxruntime dùng lại CUDA / cuDNN đi kèm)

        ort.preload_dlls()
    except Exception:
        pass
    tuy = ort.SessionOptions()
    tuy.log_severity_level = 3
    cac = [x for x in ("CUDAExecutionProvider", "CPUExecutionProvider") if x in ort.get_available_providers()]
    s = ort.InferenceSession(p, providers=cac or None, sess_options=tuy)
    if "CUDAExecutionProvider" in s.get_providers():
        print("GPU", flush=True)
    else:
        print("CPU", flush=True)
    return s


CUA = (0.5 - 0.5 * np.cos(2 * np.pi * np.arange(N_FFT) / N_FFT)).astype("float32")  # Hann tuần hoàn


def stft(x):  # x: [2, t] → [1, 4, DIM_F, khung] (thực, ảo xen kẽ theo kênh như torch.stft)
    p = N_FFT // 2
    x = np.pad(x, ((0, 0), (p, p)), mode="reflect")
    so = 1 + (x.shape[-1] - N_FFT) // HOP
    idx = np.arange(N_FFT)[None, :] + HOP * np.arange(so)[:, None]
    s = np.fft.rfft(x[:, idx] * CUA, axis=-1)  # [2, khung, bins]
    s = s[:, :, :DIM_F].transpose(0, 2, 1)  # [2, DIM_F, khung]
    ra = np.stack([s.real, s.imag], 1).reshape(4, DIM_F, so)
    return ra[None].astype("float32")


def istft(sp, dai):  # [1, 4, DIM_F, khung] → [2, dai]
    bins = N_FFT // 2 + 1
    sp = sp[0].reshape(2, 2, DIM_F, -1)
    c = np.zeros((2, bins, sp.shape[-1]), "complex64")
    c[:, :DIM_F, :] = sp[:, 0] + 1j * sp[:, 1]
    khung = np.fft.irfft(c.transpose(0, 2, 1), n=N_FFT, axis=-1) * CUA  # [2, khung, N_FFT]
    so = khung.shape[1]
    tong = N_FFT + HOP * (so - 1)
    y = np.zeros((2, tong), "float32")
    w = np.zeros(tong, "float32")
    for k in range(so):
        y[:, k * HOP:k * HOP + N_FFT] += khung[:, k]
        w[k * HOP:k * HOP + N_FFT] += CUA * CUA
    p = N_FFT // 2
    return (y / np.maximum(w, 1e-11))[:, p:p + dai]


def tach(mix, chay):  # mix [2, t] float32 → giọng [2, t]
    chunk = HOP * (DIM_T - 1)
    trim = N_FFT // 2
    gen = chunk - 2 * trim
    pad = gen + trim - (mix.shape[-1] % gen)
    m = np.concatenate((np.zeros((2, trim), "float32"), mix, np.zeros((2, pad), "float32")), 1)
    buoc = int(0.75 * chunk)
    kq = np.zeros((2, m.shape[-1]), "float32")
    chia = np.zeros((2, m.shape[-1]), "float32")
    for i in range(0, m.shape[-1], buoc):
        het = min(i + chunk, m.shape[-1])
        dai = het - i
        cua = np.tile(np.hanning(dai)[None, :], (2, 1)).astype("float32")
        phan = m[:, i:het]
        if dai < chunk:
            phan = np.concatenate((phan, np.zeros((2, chunk - dai), "float32")), 1)
        sp = stft(phan)
        sp[:, :, :3, :] = 0
        song = istft(chay(sp), chunk)
        kq[:, i:het] += song[:, :dai] * cua
        chia[:, i:het] += cua
    kq = kq / np.maximum(chia, 1e-8)
    return kq[:, trim:trim + mix.shape[-1]]


def doc(w, a, b):
    w.setpos(a)
    x = np.frombuffer(w.readframes(b - a), dtype="<i2").astype("float32") / 32768.0
    return x.reshape(-1, 2).T.copy()


def mo_ghi(p):
    g = wave.open(p, "wb")
    g.setnchannels(2)
    g.setsampwidth(2)
    g.setframerate(SR)
    return g


def ghi(g, x):
    g.writeframes((np.clip(x, -1, 1).T * 32767).astype("<i2").tobytes())


def main():
    v = json.load(open(sys.argv[1], encoding="utf-8"))
    s = phien(lay_mo_hinh(v["mo_hinh"]))
    chay = lambda sp: s.run(None, {"input": sp})[0]
    w = wave.open(v["vao"], "rb")
    if w.getnchannels() != 2 or w.getframerate() != SR or w.getsampwidth() != 2:
        raise RuntimeError("tiếng vào phải là WAV 44,1 kHz stereo 16 bit")
    tong = w.getnframes()
    gg, gn = mo_ghi(v["giong"] + ".tam"), mo_ghi(v["nen"] + ".tam")
    for a in range(0, tong, KHOI):
        b = min(a + KHOI, tong)
        a2, b2 = max(0, a - LE), min(tong, b + LE)
        mix = doc(w, a2, b2)
        dinh = float(np.abs(mix).max())
        if dinh < 1e-4:  # đoạn im lặng
            giong = np.zeros_like(mix)
        else:
            chuan = mix * (0.9 / dinh) if dinh > 0.9 else mix
            giong = tach(chuan, chay) * (dinh / 0.9 if dinh > 0.9 else 1.0)
        nen = mix - giong * BU
        ghi(gg, giong[:, a - a2:a - a2 + (b - a)])
        ghi(gn, nen[:, a - a2:a - a2 + (b - a)])
        print("TIEN", b, tong, flush=True)
    gg.close()
    gn.close()
    w.close()
    os.replace(v["giong"] + ".tam", v["giong"])
    os.replace(v["nen"] + ".tam", v["nen"])
    print("XONG", flush=True)


if __name__ == "__main__":
    main()
