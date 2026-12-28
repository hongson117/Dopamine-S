#!/usr/bin/env python3
"""
1-Click Video Assembler for Dopamine-S & Dopamine-RH v3.0.13-s16 (WireGuard Local Loopback).

Usage:
  1. After training Nam Minh voice, place 7 audio clips in `audio/`:
       audio/scene_01.wav (or .mp3 / .m4a / .flac)
       ...
       audio/scene_07.wav
  2. Run:
       python build_videos.py
  3. Outputs:
       Dopamine-S_v3.0.13-s16_WireGuard_16x9.mp4   (1920x1080, 30fps, H.264 + AAC 192k)
       Dopamine-S_v3.0.13-s16_WireGuard_9x16.mp4   (1080x1920, 30fps, H.264 + AAC 192k)
       Dopamine-S_v3.0.13-s16_WireGuard.srt        (synced UTF-8 subtitles)

Optional flags:
  --preview-silent   Render a preview with BGM only (no voice files needed) to inspect slides & subtitles.
  --no-music         Voiceover only (skip BGM mixing).
  --no-subs          Render clean video without burn-in subtitles.
  --bgm-db -22       Background music level relative to voice (default: -22 dB).
"""

import argparse
import json
import pathlib
import subprocess
import sys
from typing import List, Optional, Tuple

WORK = pathlib.Path(__file__).resolve().parent
AUDIO_DIR = WORK / "audio"
BGM_PATH = AUDIO_DIR / "bgm_ambient.wav"
SCRIPT_PATH = WORK / "script_vi.json"

AUDIO_EXTS = (".wav", ".mp3", ".m4a", ".flac", ".ogg")
FPS = 30
XFADE_SEC = 0.45
TAIL_PAD_SEC = 0.45
INTRO_PAD_SEC = 0.30


def run_cmd(cmd: List[str], desc: str) -> None:
    print(f"[RUN] {desc}")
    res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if res.returncode != 0:
        print(res.stderr[-2500:], file=sys.stderr)
        raise RuntimeError(f"Command failed ({res.returncode}): {desc}")


def ffprobe_duration(path: pathlib.Path) -> float:
    out = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            str(path),
        ],
        text=True,
    ).strip()
    return float(out)


def find_scene_audio(scene_id: int) -> Optional[pathlib.Path]:
    for ext in AUDIO_EXTS:
        p = AUDIO_DIR / f"scene_{scene_id:02d}{ext}"
        if p.exists() and p.stat().st_size > 100:
            return p
    return None


def fmt_srt_time(sec: float) -> str:
    ms = int(round(max(0.0, sec) * 1000))
    h = ms // 3_600_000
    ms %= 3_600_000
    m = ms // 60_000
    ms %= 60_000
    s = ms // 1000
    ms %= 1000
    return f"{h:02d}:{m:02d}:{s:02d},{ms:03d}"


def fmt_ass_time(sec: float) -> str:
    cs = int(round(max(0.0, sec) * 100))
    h = cs // 360_000
    cs %= 360_000
    m = cs // 6000
    cs %= 6000
    s = cs // 100
    cs %= 100
    return f"{h}:{m:02d}:{s:02d}.{cs:02d}"


def build_timeline(
    scenes: list, preview_silent: bool
) -> Tuple[List[dict], float]:
    """Compute exact start/end timeline for each scene and its subtitle lines."""
    items = []
    cursor = 0.0
    for idx, sc in enumerate(scenes):
        sid = sc["id"]
        audio_file = None if preview_silent else find_scene_audio(sid)
        if not preview_silent and audio_file is None:
            raise FileNotFoundError(
                f"Thiếu file giọng Nam Minh cho cảnh {sid:02d}: hãy đặt `audio/scene_{sid:02d}.wav` (hoặc .mp3/.m4a) rồi chạy lại."
            )
        voice_dur = 4.5 if preview_silent else ffprobe_duration(audio_file)
        lead = INTRO_PAD_SEC if idx == 0 else 0.15
        tail = TAIL_PAD_SEC + (0.65 if idx == len(scenes) - 1 else 0.0)
        clip_dur = round(lead + voice_dur + tail, 3)

        # Account for xfade overlap with previous scene
        start_t = cursor if idx == 0 else round(cursor - XFADE_SEC, 3)
        end_t = round(start_t + clip_dur, 3)

        # Split subtitle lines proportionally by character count across the voice window
        sub_lines = sc.get("subtitles") or [sc["narration"]]
        weights = [max(1, len(line)) for line in sub_lines]
        total_w = sum(weights)
        sub_cursor = start_t + lead
        timed_subs = []
        for line, w in zip(sub_lines, weights):
            seg = voice_dur * (w / total_w)
            timed_subs.append((sub_cursor, sub_cursor + seg, line))
            sub_cursor += seg

        items.append(
            {
                "id": sid,
                "audio": audio_file,
                "lead": lead,
                "voice_dur": voice_dur,
                "clip_dur": clip_dur,
                "start": start_t,
                "end": end_t,
                "subs": timed_subs,
            }
        )
        cursor = end_t
    return items, cursor


def wrap_ass_lines(text: str, max_chars: int) -> str:
    words = text.split()
    lines, cur = [], ""
    for w in words:
        cand = f"{cur} {w}".strip()
        if len(cand) <= max_chars or not cur:
            cur = cand
        else:
            lines.append(cur)
            cur = w
    if cur:
        lines.append(cur)
    return r"\N".join(lines)


def write_subtitles(items: List[dict]) -> Tuple[pathlib.Path, pathlib.Path, pathlib.Path]:
    srt_path = WORK / "Dopamine-S_v3.0.13-s16_WireGuard.srt"
    ass_16x9 = WORK / "subtitles_16x9.ass"
    ass_9x16 = WORK / "subtitles_9x16.ass"

    srt_blocks = []
    ass_events_16x9 = []
    ass_events_9x16 = []
    idx = 1
    for item in items:
        for t0, t1, text in item["subs"]:
            srt_blocks.append(f"{idx}\n{fmt_srt_time(t0)} --> {fmt_srt_time(t1)}\n{text}\n")
            safe = text.replace("\\", "\\\\").replace("{", "\\{").replace("}", "\\}")
            t16 = wrap_ass_lines(safe, 62)
            t9 = wrap_ass_lines(safe, 34)
            ass_events_16x9.append(f"Dialogue: 0,{fmt_ass_time(t0)},{fmt_ass_time(t1)},Default,,0,0,0,,{t16}")
            ass_events_9x16.append(f"Dialogue: 0,{fmt_ass_time(t0)},{fmt_ass_time(t1)},Default,,0,0,0,,{t9}")
            idx += 1

    srt_path.write_text("\n".join(srt_blocks), encoding="utf-8")

    # ASS Header: WrapStyle=0 + BorderStyle=3 draws clean translucent box behind white bold Segoe UI
    def make_ass(res_x: int, res_y: int, font_size: int, margin_lr: int, margin_v: int, events: List[str]) -> str:
        return (
            "[Script Info]\n"
            "ScriptType: v4.00+\n"
            f"PlayResX: {res_x}\n"
            f"PlayResY: {res_y}\n"
            "WrapStyle: 0\n"
            "ScaledBorderAndShadow: yes\n\n"
            "[V4+ Styles]\n"
            "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, "
            "Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, "
            "Alignment, MarginL, MarginR, MarginV, Encoding\n"
            f"Style: Default,Segoe UI,{font_size},&H00FFFFFF,&H0000FFFF,&H950B1416,&H950B1416,"
            f"-1,0,0,0,100,100,0,0,3,14,0,2,{margin_lr},{margin_lr},{margin_v},1\n\n"
            "[Events]\n"
            "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
            + "\n".join(events)
            + "\n"
        )

    ass_16x9.write_text(make_ass(1920, 1080, 42, 120, 44, ass_events_16x9), encoding="utf-8")
    ass_9x16.write_text(make_ass(1080, 1920, 42, 72, 165, ass_events_9x16), encoding="utf-8")
    return srt_path, ass_16x9, ass_9x16


def build_audio_mix(
    items: List[dict],
    total_dur: float,
    preview_silent: bool,
    no_music: bool,
    bgm_db: float,
) -> pathlib.Path:
    mix_out = AUDIO_DIR / ("mix_preview.m4a" if preview_silent else "mix_full.m4a")
    fade_out_start = max(0.0, total_dur - 1.8)

    if preview_silent:
        if no_music or not BGM_PATH.exists():
            run_cmd(
                [
                    "ffmpeg", "-y", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo",
                    "-t", f"{total_dur:.3f}", "-c:a", "aac", "-b:a", "192k", str(mix_out),
                ],
                "Generate silent preview audio track",
            )
        else:
            run_cmd(
                [
                    "ffmpeg", "-y", "-stream_loop", "-1", "-i", str(BGM_PATH),
                    "-t", f"{total_dur:.3f}",
                    "-af", f"volume=-14dB,afade=t=in:st=0:d=0.8,afade=t=out:st={fade_out_start:.3f}:d=1.8",
                    "-c:a", "aac", "-b:a", "192k", str(mix_out),
                ],
                "Render ambient BGM preview track",
            )
        return mix_out

    # Place each Nam Minh scene clip at its exact `start + lead` offset on a clean 48kHz stereo bus.
    cmd = ["ffmpeg", "-y"]
    filter_parts = []
    voice_labels = []
    for i, item in enumerate(items):
        cmd.extend(["-i", str(item["audio"])])
        delay_ms = int(round((item["start"] + item["lead"]) * 1000))
        lbl = f"v{i}"
        filter_parts.append(
            f"[{i}:a]aformat=sample_rates=48000:channel_layouts=stereo,"
            f"adelay={delay_ms}|{delay_ms}[{lbl}]"
        )
        voice_labels.append(f"[{lbl}]")

    v_bus = "".join(voice_labels) + f"amix=inputs={len(items)}:normalize=0:dropout_transition=0,"
    v_bus += f"apad=whole_dur={total_dur:.3f},atrim=0:{total_dur:.3f},"
    v_bus += "loudnorm=I=-16:TP=-1.5:LRA=11[voice]"
    filter_parts.append(v_bus)

    if not no_music and BGM_PATH.exists():
        bgm_idx = len(items)
        cmd.extend(["-stream_loop", "-1", "-i", str(BGM_PATH)])
        filter_parts.append(
            f"[{bgm_idx}:a]aformat=sample_rates=48000:channel_layouts=stereo,"
            f"atrim=0:{total_dur:.3f},volume={bgm_db:.1f}dB,"
            f"afade=t=in:st=0:d=0.8,afade=t=out:st={fade_out_start:.3f}:d=1.8[bgm]"
        )
        filter_parts.append(
            "[voice][bgm]amix=inputs=2:normalize=0:dropout_transition=0,"
            "alimiter=limit=0.95[aout]"
        )
    else:
        filter_parts.append("[voice]alimiter=limit=0.95[aout]")

    cmd.extend([
        "-filter_complex", ";".join(filter_parts),
        "-map", "[aout]",
        "-c:a", "aac", "-b:a", "192k", "-ar", "48000",
        str(mix_out),
    ])
    run_cmd(cmd, f"Mix Nam Minh voiceover + BGM ({bgm_db:.0f} dB)")
    return mix_out


def escape_ass_path(p: pathlib.Path) -> str:
    # Escape Windows drive colon and backslashes for ffmpeg libass filter
    s = str(p).replace("\\", "/")
    s = s.replace(":", "\\:")
    s = s.replace("'", "\\'")
    return s


def render_variant(
    name: str,
    slides_dir: pathlib.Path,
    width: int,
    height: int,
    items: List[dict],
    audio_mix: pathlib.Path,
    ass_path: Optional[pathlib.Path],
    out_mp4: pathlib.Path,
) -> None:
    cmd = ["ffmpeg", "-y"]
    for item in items:
        slide = slides_dir / f"scene_{item['id']:02d}.jpg"
        if not slide.exists():
            raise FileNotFoundError(f"Missing slide: {slide}")
        cmd.extend(["-loop", "1", "-t", f"{item['clip_dur']:.3f}", "-i", str(slide)])
    audio_idx = len(items)
    cmd.extend(["-i", str(audio_mix)])

    filters = []
    # Gentle Ken Burns zoom (1.00 -> 1.055) via zoompan on 2x oversampled frame for silky motion
    for i, item in enumerate(items):
        frames = max(1, int(round(item["clip_dur"] * FPS)))
        zoom_step = 0.055 / frames
        # Alternate subtle pan direction per slide for visual polish
        if i % 2 == 0:
            x_expr = "iw/2-(iw/zoom/2)"
            y_expr = "ih/2-(ih/zoom/2)"
        else:
            x_expr = "iw/2-(iw/zoom/2)+(on/180)*4"
            y_expr = "ih/2-(ih/zoom/2)"
        filters.append(
            f"[{i}:v]scale={width * 2}:{height * 2}:flags=lanczos,"
            f"zoompan=z='min(1.0+on*{zoom_step:.6f},1.055)':x='{x_expr}':y='{y_expr}':"
            f"d={frames}:s={width}x{height}:fps={FPS},"
            f"format=yuv420p,setsar=1[s{i}]"
        )

    # Chain smooth xfade transitions between consecutive scenes
    cur = "s0"
    for i in range(1, len(items)):
        offset = max(0.0, items[i]["start"])
        nxt = f"x{i}"
        filters.append(
            f"[{cur}][s{i}]xfade=transition=fade:duration={XFADE_SEC:.2f}:offset={offset:.3f}[{nxt}]"
        )
        cur = nxt

    if ass_path is not None:
        esc = escape_ass_path(ass_path)
        filters.append(f"[{cur}]ass='{esc}'[vout]")
        cur = "vout"

    cmd.extend([
        "-filter_complex", ";".join(filters),
        "-map", f"[{cur}]",
        "-map", f"{audio_idx}:a",
        "-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p",
        "-profile:v", "high", "-movflags", "+faststart",
        "-c:a", "copy", "-shortest",
        str(out_mp4),
    ])
    run_cmd(cmd, f"Render {name} ({width}x{height}) -> {out_mp4.name}")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--preview-silent", action="store_true", help="Render BGM-only preview without voice clips")
    parser.add_argument("--no-music", action="store_true", help="Skip ambient BGM")
    parser.add_argument("--no-subs", action="store_true", help="Skip burn-in subtitles")
    parser.add_argument("--bgm-db", type=float, default=-22.0, help="BGM volume in dB (default: -22)")
    args = parser.parse_args()

    scenes = json.loads(SCRIPT_PATH.read_text(encoding="utf-8"))
    items, total_dur = build_timeline(scenes, preview_silent=args.preview_silent)
    print(f"[INFO] {len(items)} scenes scheduled, total duration = {total_dur:.2f}s")

    srt_path, ass_16x9, ass_9x16 = write_subtitles(items)
    print(f"[INFO] Subtitles written: {srt_path.name}, {ass_16x9.name}, {ass_9x16.name}")

    audio_mix = build_audio_mix(
        items, total_dur, preview_silent=args.preview_silent, no_music=args.no_music, bgm_db=args.bgm_db
    )

    suffix = "_PREVIEW_NO_VOICE" if args.preview_silent else ""
    out_16x9 = WORK / f"Dopamine-S_v3.0.13-s16_WireGuard_16x9{suffix}.mp4"
    out_9x16 = WORK / f"Dopamine-S_v3.0.13-s16_WireGuard_9x16{suffix}.mp4"

    render_variant(
        "16:9 Horizontal", WORK / "slides_16x9", 1920, 1080, items, audio_mix,
        None if args.no_subs else ass_16x9, out_16x9
    )
    render_variant(
        "9:16 Vertical", WORK / "slides_9x16", 1080, 1920, items, audio_mix,
        None if args.no_subs else ass_9x16, out_9x16
    )
    print("[DONE] Rendered successfully:")
    print("  16:9 ->", out_16x9)
    print("  9:16 ->", out_9x16)
    print("  SRT  ->", srt_path)


if __name__ == "__main__":
    main()
