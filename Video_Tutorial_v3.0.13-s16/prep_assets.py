import json, pathlib, wave, struct
import numpy as np

work = pathlib.Path(r"D:\công việc\Vps Oracle hongsonpes1\Dopamine-S\Video_Tutorial_v3.0.13-s16")

scenes = [
    {
        "id": 1,
        "tag": "VẤN ĐỀ HIỆN TẠI",
        "title": "LocalDevVPN & sing-box bị chặn loopback",
        "accent": "red",
        "bullets": [
            "Apple đã gỡ LocalDevVPN khỏi App Store",
            "sing-box bị ép bỏ tính năng loopback 10.7.0.1",
            "Không cần tìm app lách luật hay thuê VPS ngoài"
        ],
        "narration": "Apple vừa gỡ LocalDevVPN khỏi App Store và buộc sing-box bỏ tính năng loopback. Nhưng nếu bạn đang dùng Dopamine ký bằng Apple ID miễn phí, từ nay bạn không cần đi tìm app lách luật hay thuê máy chủ VPS nữa.",
        "subtitles": [
            "Apple vừa gỡ LocalDevVPN khỏi App Store và buộc sing-box bỏ tính năng loopback.",
            "Dùng Dopamine ký Apple ID miễn phí nay không cần app lách luật hay thuê VPS nữa."
        ]
    },
    {
        "id": 2,
        "tag": "DOPAMINE-S & ROOTHIDE · v3.0.13-s16",
        "title": "Tích hợp sẵn WireGuard cục bộ 127.0.0.1:51820",
        "accent": "emerald",
        "bullets": [
            "Phản xạ WireGuard chạy ngay trong lõi app · 0 cần VPS",
            "100% offline ngay trên iPhone · phản hồi dưới 1 ms",
            "Hỗ trợ đầy đủ Rootless & RootHide (iOS 15.0 – 16.6.1)"
        ],
        "narration": "Phiên bản Dopamine-S và Dopamine-RH v3.0.13-s16 đã tích hợp sẵn bộ phản xạ WireGuard cục bộ 127.0.0.1 cổng 51820 ngay bên trong lõi ứng dụng. Hệ thống chạy hoàn toàn offline trên chính chiếc iPhone với độ trễ dưới một mili giây, hỗ trợ cả Rootless lẫn RootHide trên iOS 15 đến 16.6.1.",
        "subtitles": [
            "Dopamine-S & RH v3.0.13-s16 tích hợp sẵn bộ phản xạ WireGuard cục bộ 127.0.0.1:51820.",
            "Chạy 100% offline trên iPhone (<1 ms) · Hỗ trợ cả Rootless & RootHide (iOS 15 – 16.6.1)."
        ]
    },
    {
        "id": 3,
        "tag": "BƯỚC 1 · CÀI ĐẶT HOẶC NÂNG CẤP",
        "title": "Tự nâng cấp 1 chạm qua GitHub hoặc cài mới qua USB",
        "accent": "cyan",
        "bullets": [
            "Đã có bản cũ: Tự gia hạn → Kiểm tra bản mới trên GitHub → Nâng cấp 1 chạm",
            "Giữ nguyên toàn bộ dữ liệu & cấu hình Apple ID đã lưu",
            "Cài mới lần đầu: chạy bộ cài USB Windows / macOS / Linux (tự nạp pairing.plist)"
        ],
        "narration": "Bước một, cập nhật lên phiên bản s16. Nếu trên iPhone đã cài sẵn Dopamine-S bản cũ, bạn chỉ cần mở mục Tự gia hạn, bấm Kiểm tra bản mới trên GitHub rồi chọn Tải, ký và nâng cấp một chạm, giữ nguyên toàn bộ dữ liệu. Còn nếu cài mới lần đầu, hãy cắm cáp chạy bộ cài USB trên Windows, macOS hoặc Linux để tự nạp sẵn file ghép nối.",
        "subtitles": [
            "Bước 1: Đã có bản cũ → Tự gia hạn → Kiểm tra bản mới trên GitHub → Nâng cấp 1 chạm.",
            "Cài mới lần đầu: chạy bộ cài USB Windows/macOS/Linux để tự nạp sẵn file ghép nối."
        ]
    },
    {
        "id": 4,
        "tag": "BƯỚC 2 · CÀI WIREGUARD CHÍNH CHỦ",
        "title": "Tải WireGuard App Store & kiểm tra lõi cục bộ",
        "accent": "emerald",
        "bullets": [
            "Tải miễn phí app WireGuard chính chủ trên App Store (iOS 15+)",
            "Mở Dopamine-S / Dopamine-RH → vào mục Tự gia hạn",
            "Kiểm tra dòng xanh: WireGuard cục bộ (127.0.0.1:51820): Đang sẵn sàng"
        ],
        "narration": "Bước hai, tải miễn phí ứng dụng WireGuard chính chủ trên App Store, tương thích từ iOS 15 trở lên. Sau đó mở Dopamine, vào mục Tự gia hạn và kiểm tra dòng trạng thái màu xanh: WireGuard cục bộ 127.0.0.1 cổng 51820 đang sẵn sàng, không cần VPS.",
        "subtitles": [
            "Bước 2: Tải miễn phí app WireGuard chính chủ trên App Store (iOS 15+).",
            "Mở Dopamine → Tự gia hạn → thấy dòng xanh \"WireGuard cục bộ (127.0.0.1:51820): Đang sẵn sàng\"."
        ]
    },
    {
        "id": 5,
        "tag": "BƯỚC 3 · XUẤT LOOPBACK.CONF 1 CHẠM",
        "title": "Nạp cấu hình vào WireGuard không cần gõ tay",
        "accent": "indigo",
        "bullets": [
            "Bấm \"Xuất & Thiết lập Loopback.conf cho WireGuard (0 cần VPS)\"",
            "Chọn \"Xuất / Chia sẻ Loopback.conf sang WireGuard\"",
            "Chạm biểu tượng WireGuard → bấm Lưu (0 cần nhập tay hay proxy)"
        ],
        "narration": "Bước ba, ngay trong màn hình Tự gia hạn, bấm nút Xuất và Thiết lập Loopback chấm conf cho WireGuard. Chọn Xuất sang WireGuard, chạm vào biểu tượng WireGuard rồi bấm Lưu. Bạn không cần nhập tay hay cài đặt bất kỳ máy chủ proxy nào cả.",
        "subtitles": [
            "Bước 3: Bấm \"Xuất & Thiết lập Loopback.conf cho WireGuard (0 cần VPS)\".",
            "Chọn Xuất sang WireGuard → chạm biểu tượng WireGuard → Lưu (không cần gõ tay)."
        ]
    },
    {
        "id": 6,
        "tag": "BƯỚC 4 · BẬT WIREGUARD & GIA HẠN 7 NGÀY",
        "title": "Kiểm tra kết nối 10.7.0.1 & gia hạn chỉ 2 giây",
        "accent": "emerald",
        "bullets": [
            "Mở WireGuard bật công tắc Loopback",
            "Quay lại Dopamine → Kiểm tra kết nối 10.7.0.1 → Gia hạn ngay (+7 ngày)",
            "Mẹo: nếu máy có SideStore chạy nền, vuốt đóng SideStore để nhả cổng 51820"
        ],
        "narration": "Bước bốn, mở WireGuard bật công tắc Loopback, sau đó quay lại Dopamine bấm Kiểm tra kết nối 10.7.0.1 và bấm Gia hạn ngay để cộng thêm 7 ngày chỉ trong khoảng hai giây. Một lưu ý nhỏ, nếu máy có cài SideStore đang chạy nền, hãy vuốt đóng SideStore trước để nhả cổng 51820.",
        "subtitles": [
            "Bước 4: Bật công tắc Loopback trong WireGuard → quay lại bấm \"Kiểm tra kết nối 10.7.0.1\".",
            "Bấm \"Gia hạn ngay (+7 ngày)\" (~2 giây). Mẹo: vuốt đóng SideStore nếu đang chạy nền."
        ]
    },
    {
        "id": 7,
        "tag": "HOÀN TẤT · MIỄN PHÍ & MÃ NGUỒN MỞ",
        "title": "Tải ngay v3.0.13-s16 tại GitHub",
        "accent": "emerald",
        "bullets": [
            "Tự gia hạn 7 ngày & tự nâng cấp ngay trên iPhone, 0 cần máy tính",
            "Bền vững với WireGuard chính chủ App Store · ưu tiên LocalDevVPN › WireGuard",
            "github.com/hongson117/Dopamine-S"
        ],
        "narration": "Hoàn tất. Từ bây giờ bạn hoàn toàn chủ động tự gia hạn và tự nâng cấp Dopamine ngay trên iPhone bằng WireGuard chính chủ, miễn phí một trăm phần trăm và không còn lo Apple gỡ app VPN loopback nữa. Tải ngay phiên bản v3.0.13-s16 tại GitHub hongson117 gạch chéo Dopamine gạch ngang S.",
        "subtitles": [
            "Chủ động tự gia hạn & tự nâng cấp Dopamine ngay trên iPhone bằng WireGuard chính chủ.",
            "Tải ngay v3.0.13-s16 miễn phí tại: github.com/hongson117/Dopamine-S"
        ]
    }
]

(work / "script_vi.json").write_text(json.dumps(scenes, ensure_ascii=False, indent=2), encoding="utf-8")

# Write clean human/TTS recording sheet for Nam Minh model
lines = [
    "KỊCH BẢN THU ÂM NAM MINH — DOPAMINE-S & ROOTHIDE v3.0.13-s16 (WIREGUARD 0 CẦN VPS)",
    "=" * 78,
    "Hướng dẫn xuất audio khi train xong giọng Nam Minh:",
    "  Đặt 7 tệp âm thanh vào thư mục audio/ theo tên:",
    "    audio/scene_01.wav (hoặc .mp3 / .m4a) ... audio/scene_07.wav",
    "  Sau đó chạy:  python build_videos.py",
    "=" * 78,
    ""
]
for s in scenes:
    lines.append(f"[scene_{s['id']:02d}] {s['tag']} — {s['title']}")
    lines.append(s["narration"])
    lines.append("")
(work / "Kich_Ban_Thu_Am_Nam_Minh.txt").write_text("\n".join(lines), encoding="utf-8")

# Synthesize lush, warm modern tech-ambient stereo BGM (120 seconds, 48kHz)
sr = 48000
dur = 120.0
n = int(sr * dur)
t = np.linspace(0, dur, n, endpoint=False, dtype=np.float32)

# Warm Dm9 -> Bbmaj7 -> Fmaj7 -> Csus2 progression (4s per chord, 16s loop)
chords = [
    [146.83, 220.00, 261.63, 329.63, 349.23],  # Dm9
    [116.54, 174.61, 220.00, 293.66, 349.23],  # Bbmaj7
    [174.61, 220.00, 261.63, 329.63, 392.00],  # Fmaj9
    [130.81, 196.00, 261.63, 293.66, 392.00],  # Csus2
]

left = np.zeros(n, dtype=np.float32)
right = np.zeros(n, dtype=np.float32)
chord_len = int(4.0 * sr)
num_chords = int(np.ceil(n / chord_len))

for idx in range(num_chords):
    start = idx * chord_len
    end = min(n, start + chord_len)
    seg_n = end - start
    lt = np.arange(seg_n, dtype=np.float32) / sr
    # Smooth Hann-like attack/release envelope per chord (overlap-friendly)
    env = np.minimum(1.0, lt / 0.65) * np.minimum(1.0, (seg_n / sr - lt) / 0.85)
    env = np.clip(env, 0.0, 1.0)
    notes = chords[idx % len(chords)]
    pad_l = np.zeros(seg_n, dtype=np.float32)
    pad_r = np.zeros(seg_n, dtype=np.float32)
    for k, f in enumerate(notes):
        detune = 1.0 + (0.0018 if k % 2 == 0 else -0.0018)
        w = 0.22 / (1.0 + 0.18 * k)
        # Warm sine + gentle 2nd harmonic
        sig_l = np.sin(2.0 * np.pi * f * lt) + 0.18 * np.sin(2.0 * np.pi * (2.0 * f) * lt)
        sig_r = np.sin(2.0 * np.pi * (f * detune) * lt + 0.4) + 0.18 * np.sin(2.0 * np.pi * (2.0 * f * detune) * lt + 0.4)
        pad_l += w * sig_l
        pad_r += w * sig_r
    # Soft subtle rhythmic pulse (96 BPM eighth-note shimmer, very gentle)
    pulse = 0.88 + 0.12 * np.sin(2.0 * np.pi * (96.0 / 60.0) * lt)
    # Gentle plucked bell arpeggio note on beat 1 and beat 3
    arp_f = notes[2 + (idx % 2)] * 2.0
    arp_env1 = np.exp(-lt * 3.8)
    arp_t2 = np.maximum(0.0, lt - 2.0)
    arp_env2 = np.where(lt >= 2.0, np.exp(-arp_t2 * 3.8), 0.0)
    arp = 0.06 * (arp_env1 * np.sin(2.0 * np.pi * arp_f * lt) + arp_env2 * np.sin(2.0 * np.pi * (notes[4] * 2.0) * arp_t2))
    left[start:end] += (pad_l * pulse + arp * 0.9) * env
    right[start:end] += (pad_r * pulse + arp * 1.1) * env

# Normalize BGM cleanly to -18 dBFS peak (build_videos.py will further scale to -22 dB under voice)
peak = max(float(np.max(np.abs(left))), float(np.max(np.abs(right))), 1e-6)
gain = (10.0 ** (-6.0 / 20.0)) / peak
left = np.clip(left * gain, -1.0, 1.0)
right = np.clip(right * gain, -1.0, 1.0)
stereo = np.empty(n * 2, dtype=np.int16)
stereo[0::2] = (left * 32767.0).astype(np.int16)
stereo[1::2] = (right * 32767.0).astype(np.int16)

bgm_path = work / "audio" / "bgm_ambient.wav"
with wave.open(str(bgm_path), "wb") as wf:
    wf.setnchannels(2)
    wf.setsampwidth(2)
    wf.setframerate(sr)
    wf.writeframes(stereo.tobytes())

print("WROTE:", work / "script_vi.json")
print("WROTE:", work / "Kich_Ban_Thu_Am_Nam_Minh.txt")
print("WROTE:", bgm_path, "bytes=", bgm_path.stat().st_size)
