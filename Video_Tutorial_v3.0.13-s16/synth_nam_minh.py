#!/usr/bin/env python3
"""Synthesize all 7 Dopamine-S tutorial voiceover clips using the newly trained
local `Giọng Nam - Vi` (Nam Minh cũ, speaker_id=0) bilingual TinyVoca-Bi v1.2 ONNX model
with the exact Sach-Mo bilingual VI+EN frontend and native trimAndPadAudio shaping."""

from __future__ import annotations

import json
import math
import pathlib
import subprocess
import sys
import time
from typing import List, Optional

import numpy as np
import onnxruntime as ort
import soundfile as sf

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8")
if hasattr(sys.stderr, "reconfigure"):
    sys.stderr.reconfigure(encoding="utf-8")

WORK = pathlib.Path(__file__).resolve().parent
AUDIO_DIR = WORK / "audio"
AUDIO_DIR.mkdir(parents=True, exist_ok=True)

UI_DIR = pathlib.Path(
    r"C:\Users\ASUS\Documents\Codex\2026-12-10\t-i-c-n-l-m\outputs\Sach-Mo-Antigravity-v0.4.3\app\src\main\assets\ui"
)
MODEL_FP32 = pathlib.Path(
    r"C:\Users\ASUS\Documents\Codex\2026-12-10\t-i-c-n-l-m\work\tinyvoca-bi\full_run_v1_tr_d_clean\tiny-voca-bi-v1.2-clean-s1200-fp32.onnx"
)
MODEL_FP16 = pathlib.Path(
    r"D:\công việc\Lich van nien\build\tts\tiny-voca-bi-v1-fp16.onnx"
)
MODEL_PATH = MODEL_FP32 if MODEL_FP32.exists() else MODEL_FP16

SAMPLE_RATE = 24000
SPEED = 1.0
PAUSE = 1.0

# Spoken-form script tuned for crisp bilingual VI+EN delivery (on-screen subtitles stay in script_vi.json)
SPOKEN_SCENES = [
    (
        1,
        "Apple vừa gỡ Local Dev VPN khỏi App Store và buộc sing-box bỏ tính năng loopback. "
        "Nhưng nếu bạn đang dùng Dopamine ký bằng Apple ID miễn phí, "
        "từ nay bạn không cần đi tìm app lách luật hay thuê máy chủ VPS nữa.",
    ),
    (
        2,
        "Phiên bản Dopamine S và Dopamine Root Hide ba chấm không chấm mười ba bản S mười sáu "
        "đã tích hợp sẵn bộ phản xạ Wire Guard cục bộ một hai bảy chấm không chấm không chấm một, "
        "cổng năm một tám hai không ngay bên trong lõi ứng dụng. "
        "Hệ thống chạy hoàn toàn offline trên chính chiếc iPhone với độ trễ dưới một mi li giây, "
        "hỗ trợ cả Rootless lẫn Root Hide trên iOS mười lăm đến mười sáu chấm sáu chấm một.",
    ),
    (
        3,
        "Bước một, nếu cài mới lần đầu, hãy cắm cáp USB nối iPhone với laptop, bấm Tin cậy trên điện thoại rồi mở bộ cài trên Windows, mac OS hoặc Linux. "
        "Khi cửa sổ dòng lệnh hiện ra ba lựa chọn: bấm số một hoặc phím Enter để cài mới bằng Apple ID kèm tự nạp sẵn file ghép nối và tự gia hạn bảy ngày. "
        "Chọn số hai nếu máy đã cài sẵn và chỉ cần sửa file ghép nối không cần cài lại, hoặc chọn số ba để kiểm tra danh sách iPhone đang cắm cáp.",
    ),
    (
        4,
        "Còn nếu trên iPhone của bạn đã cài sẵn Dopamine S bản cũ, bạn không cần cắm cáp vào máy tính nữa. "
        "Chỉ cần mở mục Tự gia hạn, bấm Kiểm tra bản mới trên GitHub rồi chọn Tải, ký và nâng cấp một chạm lên phiên bản S mười sáu, "
        "giữ nguyên toàn bộ dữ liệu và cấu hình Apple ID đã lưu.",
    ),
    (
        5,
        "Bước hai, tải miễn phí ứng dụng Wire Guard chính chủ trên App Store, tương thích từ iOS mười lăm trở lên. "
        "Sau đó mở Dopamine, vào mục Tự gia hạn và kiểm tra dòng trạng thái màu xanh: "
        "Wire Guard cục bộ một hai bảy chấm không chấm không chấm một, cổng năm một tám hai không đang sẵn sàng, không cần VPS.",
    ),
    (
        6,
        "Bước ba, ngay trong màn hình Tự gia hạn, bấm nút Xuất và Thiết lập Loopback chấm conf cho Wire Guard. "
        "Chọn Xuất sang Wire Guard, chạm vào biểu tượng Wire Guard rồi bấm Lưu. "
        "Bạn không cần nhập tay hay cài đặt bất kỳ máy chủ proxy nào cả.",
    ),
    (
        7,
        "Bước bốn, mở Wire Guard bật công tắc Loopback, sau đó quay lại Dopamine "
        "bấm Kiểm tra kết nối mười chấm bảy chấm không chấm một và bấm Gia hạn ngay để cộng thêm bảy ngày chỉ trong khoảng hai giây. "
        "Một lưu ý nhỏ, nếu máy có cài Side Store đang chạy nền, hãy vuốt đóng Side Store trước để nhả cổng năm một tám hai không.",
    ),
    (
        8,
        "Hoàn tất. Từ bây giờ bạn hoàn toàn chủ động tự gia hạn và tự nâng cấp Dopamine ngay trên iPhone bằng Wire Guard chính chủ, "
        "miễn phí một trăm phần trăm và không còn lo Apple gỡ app VPN loopback nữa. "
        "Tải ngay phiên bản ba chấm không chấm mười ba bản S mười sáu tại GitHub hồng sơn một một bảy gạch chéo Dopamine gạch ngang S.",
    ),
]


def is_trailing_punct_token(tok_id: int) -> bool:
    return tok_id == 2 or (4 <= tok_id <= 10) or (110 <= tok_id <= 114)


def target_gap_ms(join_end: str) -> float:
    return {
        "technical": 15.0,
        "comma": 200.0,
        "clause": 300.0,
        "paragraph": 580.0,
    }.get(join_end, 380.0)


def quiet_edge_raw(pcm: np.ndarray, first: bool, limit: int) -> int:
    quiet = 0
    n = len(pcm)
    while quiet + 240 <= limit:
        at = quiet if first else n - quiet - 240
        seg = pcm[at : at + 240].astype(np.float64)
        if not np.all(np.isfinite(seg)):
            return quiet
        rms = float(np.sqrt(np.mean(seg * seg)))
        peak = float(np.max(np.abs(seg)))
        crossings = int(np.sum((seg[1:] >= 0.0) != (seg[:-1] >= 0.0)))
        x = seg[96:]
        y = seg[:-96]
        corr = float(np.dot(x, y))
        a = float(np.dot(x, x))
        b = float(np.dot(y, y))
        if peak > 0.004 or rms > 0.0012 or (rms > 0.00018 and (crossings > 30 or corr > 0.55 * math.sqrt(a * b))):
            break
        quiet += 240
    return quiet


def trim_and_pad_audio(
    pcm: np.ndarray,
    phoneme_ids: List[int],
    durations: Optional[np.ndarray],
    join_start: str,
    join_end: str,
    speed: float,
) -> np.ndarray:
    if durations is None or len(durations) != len(phoneme_ids):
        return pcm
    if np.any(durations < 0) or int(np.sum(durations)) * 256 != len(pcm):
        return pcm

    lead_limit = min(len(pcm), int(durations[0]) * 256)
    lead_quiet = quiet_edge_raw(pcm, True, lead_limit)
    if join_start == "technical":
        trim_a = max(0, lead_quiet - 240)
    elif join_start != "start":
        trim_a = max(0, lead_quiet - 480)
    else:
        trim_a = 0

    tail_frames = 0
    k = len(durations) - 1
    while k >= 1 and is_trailing_punct_token(phoneme_ids[k]):
        tail_frames += int(durations[k])
        k -= 1
    tail_limit = min(len(pcm) - trim_a, tail_frames * 256)
    tail_quiet = quiet_edge_raw(pcm, False, tail_limit)

    spd = min(1.5, max(0.6, float(speed)))
    next_lead = 240 if join_end == "technical" else 480
    target_tail = max(240, int(round((target_gap_ms(join_end) / math.sqrt(spd)) * 24.0)) - next_lead)

    trim_b = 0
    pad_b = 0
    if join_end == "technical":
        trim_b = max(0, tail_quiet - 240)
    elif tail_quiet > target_tail:
        trim_b = max(0, min(tail_quiet - 240, tail_quiet - target_tail))
    elif tail_quiet < target_tail:
        pad_b = min(SAMPLE_RATE, target_tail - tail_quiet)

    if len(pcm) - trim_a - trim_b < 960:
        trim_a = 0
        trim_b = 0
    if trim_a == 0 and trim_b == 0 and pad_b == 0:
        return pcm

    core = pcm[trim_a : len(pcm) - trim_b].copy()
    fade = min(96, len(core) // 2)
    if fade > 0:
        ramp = np.arange(fade, dtype=np.float32) / float(fade)
        if trim_a > 0:
            core[:fade] *= ramp
        if trim_b > 0 or pad_b > 0:
            core[-fade:] *= ramp[::-1]
    if pad_b > 0:
        return np.concatenate([core, np.zeros(pad_b, dtype=np.float32)])
    return core


def tokenize_scenes_with_node(scenes: list[tuple[int, str]], speed: float) -> list[dict]:
    ui_url = UI_DIR.as_uri()
    data_dir = (UI_DIR / "dizione" / "data").as_posix() + "/"
    node_code = f"""
import {{ readFileSync }} from "node:fs";
import {{ buildBilingualChunksAsync }} from "{ui_url}/english-g2p.js";
const DATA = {json.dumps(data_dir)};
const readAsset = async (n) => new Uint8Array(readFileSync(DATA + n));
const scenes = JSON.parse(readFileSync(0, "utf8"));
const out = [];
for (const [id, text] of scenes) {{
  const chunks = await buildBilingualChunksAsync(text, "male", "smart", false, {{ readAsset, speed: {speed} }});
  out.push({{ id, text, chunks }});
}}
process.stdout.write(JSON.stringify(out));
"""
    res = subprocess.run(
        ["node", "--input-type=module", "-e", node_code],
        input=json.dumps(scenes, ensure_ascii=False),
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    )
    return json.loads(res.stdout)


def main() -> None:
    print(f"[INFO] Model: {MODEL_PATH} ({MODEL_PATH.stat().st_size / 1e6:.2f} MB)")
    tokenized = tokenize_scenes_with_node(SPOKEN_SCENES, SPEED)

    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 4
    opts.inter_op_num_threads = 1
    opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
    sess = ort.InferenceSession(str(MODEL_PATH), sess_options=opts, providers=["CPUExecutionProvider"])

    meta = sess.get_modelmeta().custom_metadata_map
    style_codebook = np.array(json.loads(meta["style_codebook"]), dtype=np.float32)
    print(f"[INFO] Loaded ONNX + style_codebook {style_codebook.shape}, speaker_id=0 (Giọng Nam - Vi)")

    total_audio_sec = 0.0
    total_infer_sec = 0.0

    for sc in tokenized:
        sid = sc["id"]
        chunks = sc["chunks"]
        pieces: List[np.ndarray] = []
        t0 = time.perf_counter()

        for ci, ch in enumerate(chunks):
            p_ids = [min(114, max(0, int(x))) for x in ch["phonemeIds"]]
            n = len(p_ids)
            if n <= 2:
                continue
            spk_id = 0  # Force Giọng Nam - Vi (Nam Minh cũ)
            st_id = min(3, max(0, int(ch.get("styleId", 0))))
            feed = {
                "phoneme_ids": np.array([p_ids], dtype=np.int64),
                "tone_ids": np.array([[min(6, max(0, int(x))) for x in ch["toneIds"]]], dtype=np.int64),
                "lexical_stress": np.array([[min(2, max(0, int(x))) for x in ch["lexicalStress"]]], dtype=np.int64),
                "syl_pos": np.array([[min(3, max(0, int(x))) for x in ch["sylPos"]]], dtype=np.int64),
                "lang_id": np.array([[min(2, max(0, int(x))) for x in ch["langId"]]], dtype=np.int64),
                "is_pause": np.array([[min(1, max(0, int(x))) for x in ch["isPause"]]], dtype=np.int64),
                "stress_vi": np.array(ch["stressVi"], dtype=np.float32).reshape(1, n, 3),
                "discourse_flags": np.array(ch["discourseFlags"], dtype=np.float32).reshape(1, n, 12),
                "speaker_id": np.array([spk_id], dtype=np.int64),
                "style_vec": style_codebook[st_id : st_id + 1],
                "speed": np.array([SPEED], dtype=np.float32),
                "pitch_shift": np.array([0.0], dtype=np.float32),
                "pause": np.array([PAUSE], dtype=np.float32),
            }
            outputs = sess.run(None, feed)
            raw = np.asarray(outputs[0], dtype=np.float32).reshape(-1)
            durs = np.asarray(outputs[1], dtype=np.int64).reshape(-1) if len(outputs) > 1 else None

            join_start = ch.get("joinStart") or ("start" if ci == 0 else "sentence")
            # Keep last chunk end trimmed cleanly without excessive trailing silence (build_videos adds scene pad)
            join_end = "comma" if ci == len(chunks) - 1 else (ch.get("joinEnd") or "sentence")
            shaped = trim_and_pad_audio(raw, p_ids, durs, join_start, join_end, SPEED)
            pieces.append(shaped)

        wav = np.concatenate(pieces) if pieces else np.zeros(SAMPLE_RATE, dtype=np.float32)
        # Gentle peak ceiling to prevent clipping prior to ffmpeg loudnorm
        peak = float(np.max(np.abs(wav))) if wav.size else 0.0
        if peak > 0.95:
            wav = wav * (0.95 / peak)

        out_path = AUDIO_DIR / f"scene_{sid:02d}.wav"
        sf.write(str(out_path), wav, SAMPLE_RATE, subtype="PCM_16")
        infer_s = time.perf_counter() - t0
        dur_s = len(wav) / float(SAMPLE_RATE)
        total_audio_sec += dur_s
        total_infer_sec += infer_s
        print(
            f"[SCENE {sid:02d}] {len(chunks)} chunks -> {out_path.name} "
            f"| dur={dur_s:.2f}s | synth={infer_s:.2f}s (RTF={infer_s/max(dur_s, 1e-6):.3f}) | peak={peak:.3f}"
        )

    print(f"[DONE] Synthesized {len(tokenized)} scenes: total audio={total_audio_sec:.2f}s in {total_infer_sec:.2f}s")


if __name__ == "__main__":
    main()
