#!/usr/bin/env python3
"""
Compose 14 native high-craft tutorial slides (7x 1920x1080 + 7x 1080x1920)
for Dopamine-S & Dopamine-RH v3.0.13-s16 (WireGuard Local Loopback).
"""

import json
import pathlib
from PIL import Image, ImageDraw, ImageFilter, ImageFont

WORK = pathlib.Path(__file__).resolve().parent
ART = WORK / "art"
OUT_16X9 = WORK / "slides_16x9"
OUT_9X16 = WORK / "slides_9x16"
OUT_16X9.mkdir(parents=True, exist_ok=True)
OUT_9X16.mkdir(parents=True, exist_ok=True)

FONT_BOLD = r"C:\Windows\Fonts\segoeuib.ttf"
FONT_SEMI = r"C:\Windows\Fonts\seguisb.ttf"
FONT_REG = r"C:\Windows\Fonts\segoeui.ttf"
FONT_MONO = r"C:\Windows\Fonts\consolab.ttf"

ACCENTS = {
    "red": ((239, 68, 68), (255, 118, 118)),
    "emerald": ((16, 185, 129), (110, 231, 183)),
    "cyan": ((6, 182, 212), (103, 232, 249)),
    "indigo": ((99, 102, 241), (165, 180, 252)),
}

ART_MAP = {
    1: "art_1_wireguard_rise.jpg",
    2: "art_5_loopback_transfer.jpg",
    3: "art_3_usb_cloud_sync.jpg",
    4: "art_3_usb_cloud_sync.jpg",
    5: "art_1_wireguard_rise.jpg",
    6: "art_5_loopback_transfer.jpg",
    7: "art_6_renewal_success.jpg",
    8: "art_6_renewal_success.jpg",
}


def load_font(path: str, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(path, size)


def wrap_text(draw: ImageDraw.ImageDraw, text: str, font: ImageFont.FreeTypeFont, max_w: int) -> list[str]:
    words = text.split()
    lines, cur = [], ""
    for w in words:
        cand = f"{cur} {w}".strip()
        bbox = draw.textbbox((0, 0), cand, font=font)
        if bbox[2] - bbox[0] <= max_w or not cur:
            cur = cand
        else:
            lines.append(cur)
            cur = w
    if cur:
        lines.append(cur)
    return lines


def draw_rounded_card(
    base: Image.Image,
    box: tuple[int, int, int, int],
    radius: int,
    fill: tuple[int, int, int, int],
    border: tuple[int, int, int, int],
    border_w: int = 2,
) -> None:
    overlay = Image.new("RGBA", base.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(overlay)
    d.rounded_rectangle(box, radius=radius, fill=fill, outline=border, width=border_w)
    base.alpha_composite(overlay)


def draw_left_scrim(base: Image.Image, stop_x: int, max_alpha: int = 235) -> None:
    w, h = base.size
    grad = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(grad)
    for x in range(w):
        if x < stop_x * 0.62:
            a = max_alpha
        elif x < stop_x:
            ratio = 1.0 - (x - stop_x * 0.62) / (stop_x * 0.38)
            a = int(max_alpha * (ratio ** 1.4))
        else:
            a = 0
        if a > 0:
            d.line([(x, 0), (x, h)], fill=(7, 17, 19, a))
    # Subtle bottom dark gradient for burn-in subtitle legibility
    for y in range(h - 210, h):
        ratio = (y - (h - 210)) / 210.0
        a = int(195 * (ratio ** 1.2))
        d.line([(0, y), (w, y)], fill=(5, 11, 13, a))
    base.alpha_composite(grad)


def draw_vertical_scrim(base: Image.Image) -> None:
    w, h = base.size
    grad = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(grad)
    # Top soft vignette
    for y in range(0, 320):
        ratio = 1.0 - y / 320.0
        d.line([(0, y), (w, y)], fill=(7, 17, 19, int(215 * (ratio ** 1.3))))
    # Lower half solid-to-translucent scrim for crisp cards + bottom subtitle safe zone
    for y in range(620, h):
        ratio = min(1.0, (y - 620) / 260.0)
        d.line([(0, y), (w, y)], fill=(7, 17, 19, int(238 * (ratio ** 1.15))))
    base.alpha_composite(grad)


def draw_laptop_cmd_widget(base: Image.Image, x: int, y: int, w: int, compact: bool = False) -> None:
    """Razor-sharp Windows Terminal mockup replicating the real USB installer CMD screen
    with glowing callout highlighting Option 1 (Enter = 1) vs Options 2 & 3."""
    h = 472 if compact else 510
    pad = 22 if compact else 24
    # Outer window frame + soft glow border
    draw_rounded_card(base, (x, y, x + w, y + h), 20, (12, 14, 18, 246), (56, 189, 248, 175), 2)
    # Windows 11 Terminal title bar
    tb_h = 46
    draw_rounded_card(base, (x + 2, y + 2, x + w - 2, y + tb_h), 18, (28, 32, 40, 255), (255, 255, 255, 22), 1)
    d = ImageDraw.Draw(base)
    # Active tab pill in titlebar
    draw_rounded_card(base, (x + 14, y + 8, x + 325, y + tb_h), 10, (12, 14, 18, 255), (255, 255, 255, 28), 1)
    d = ImageDraw.Draw(base)
    f_tab = load_font(FONT_SEMI, 17)
    d.text((x + 28, y + 15), ">_  C:\\WINDOWS\\system32\\cmd.exe", font=f_tab, fill=(228, 234, 242, 245))
    # Window controls top-right (minimize, maximize, close)
    d.text((x + w - 88, y + 12), "—   □   ×", font=load_font(FONT_REG, 18), fill=(170, 182, 198, 210))

    # Monospace terminal header banner
    f_mono_b = load_font(FONT_MONO, 18 if compact else 17)
    f_mono = load_font(r"C:\Windows\Fonts\consola.ttf", 17 if compact else 16)
    f_badge = load_font(FONT_BOLD, 16 if compact else 15)

    cy = y + tb_h + 18
    eq_line = "=" * (54 if compact else 52)
    d.text((x + pad, cy), eq_line, font=f_mono, fill=(148, 163, 184, 230))
    cy += 24
    d.text((x + pad + 6, cy), "Bo Cai Dopamine-S / RootHide cho Windows (iPhone & iPad)", font=f_mono_b, fill=(241, 245, 249, 255))
    cy += 24
    d.text((x + pad, cy), eq_line, font=f_mono, fill=(148, 163, 184, 230))
    cy += 34

    # Option 1 — HIGHLIGHTED IN GLOWING EMERALD
    opt1_h = 84 if compact else 90
    draw_rounded_card(
        base,
        (x + pad - 6, cy, x + w - pad + 6, cy + opt1_h),
        14,
        (16, 185, 129, 44),
        (52, 211, 153, 245),
        3,
    )
    d = ImageDraw.Draw(base)
    # Green pill badge inside top-right of option 1
    b1_txt = "MẶC ĐỊNH · CHỌN 1 / ENTER"
    b1_bb = d.textbbox((0, 0), b1_txt, font=f_badge)
    b1_w = b1_bb[2] - b1_bb[0] + 22
    draw_rounded_card(
        base,
        (x + w - pad - b1_w - 4, cy + 10, x + w - pad - 4, cy + 36),
        13,
        (16, 185, 129, 240),
        (167, 243, 208, 255),
        1,
    )
    d = ImageDraw.Draw(base)
    d.text((x + w - pad - b1_w + 7, cy + 13), b1_txt, font=f_badge, fill=(6, 28, 20, 255))
    d.text((x + pad + 8, cy + 12), "1. Cai Dopamine-S / RH (Apple ID)", font=f_mono_b, fill=(167, 243, 208, 255))
    d.text((x + pad + 34, cy + 44), "+ Nap san pairing.plist & Tu gia han 7 ngay", font=f_mono, fill=(236, 253, 245, 245))
    cy += opt1_h + 14

    # Option 2 — Subtle cyan card
    opt2_h = 68 if compact else 72
    draw_rounded_card(
        base,
        (x + pad - 6, cy, x + w - pad + 6, cy + opt2_h),
        12,
        (30, 41, 59, 175),
        (103, 232, 249, 115),
        1,
    )
    d = ImageDraw.Draw(base)
    d.text((x + pad + 8, cy + 10), "2. Sua / Cap nhat file ghep noi (--pair-only)", font=f_mono_b, fill=(186, 230, 253, 250))
    d.text((x + pad + 34, cy + 36), "Da cai san app, chi sua ghep noi (khong cai lai)", font=f_mono, fill=(186, 204, 224, 225))
    cy += opt2_h + 12

    # Option 3 — Subtle slate card
    opt3_h = 62 if compact else 64
    draw_rounded_card(
        base,
        (x + pad - 6, cy, x + w - pad + 6, cy + opt3_h),
        12,
        (24, 31, 44, 165),
        (148, 163, 184, 85),
        1,
    )
    d = ImageDraw.Draw(base)
    d.text((x + pad + 8, cy + 10), "3. Xem danh sach iPhone/iPad dang cam USB", font=f_mono, fill=(203, 213, 225, 240))
    d.text((x + pad + 34, cy + 34), "Kiem tra laptop da nhan cap & bam Tin cay chua", font=f_mono, fill=(148, 163, 184, 215))
    cy += opt3_h + 18

    # Interactive prompt line with green "1" + cursor block
    prompt_txt = "Chon che do (1/2/3, Enter = 1): "
    d.text((x + pad, cy), prompt_txt, font=f_mono_b, fill=(226, 232, 240, 255))
    pw = d.textbbox((0, 0), prompt_txt, font=f_mono_b)[2]
    d.text((x + pad + pw + 2, cy), "1", font=f_mono_b, fill=(52, 211, 153, 255))
    d.rectangle((x + pad + pw + 18, cy + 2, x + pad + pw + 30, cy + 21), fill=(52, 211, 153, 235))


def draw_dopamine_ui_widget(base: Image.Image, x: int, y: int, w: int, highlight: str) -> None:
    """Crisp dark-glass iOS UI mockup replicating the real Dopamine-S v3.0.13-s16 renewal card."""
    pad = 26
    h = 460
    draw_rounded_card(base, (x, y, x + w, y + h), 28, (14, 24, 27, 232), (255, 255, 255, 48), 2)
    d = ImageDraw.Draw(base)
    f_hdr = load_font(FONT_BOLD, 26)
    f_st = load_font(FONT_SEMI, 20)
    f_sm = load_font(FONT_REG, 18)
    f_btn = load_font(FONT_BOLD, 20)

    d.text((x + pad, y + 22), "Tự gia hạn Dopamine-S / RH", font=f_hdr, fill=(255, 255, 255, 255))
    d.line([(x + pad, y + 64), (x + w - pad, y + 64)], fill=(255, 255, 255, 32), width=1)

    # Green ready pill
    pill_box = (x + pad, y + 80, x + w - pad, y + 148)
    draw_rounded_card(
        base,
        pill_box,
        16,
        (16, 185, 129, 36) if highlight == "ready" else (16, 185, 129, 22),
        (52, 211, 153, 190) if highlight == "ready" else (52, 211, 153, 95),
        2 if highlight == "ready" else 1,
    )
    d = ImageDraw.Draw(base)
    d.ellipse((x + pad + 18, y + 104, x + pad + 34, y + 120), fill=(52, 211, 153, 255))
    d.text((x + pad + 46, y + 90), "WireGuard cục bộ (127.0.0.1:51820):", font=f_st, fill=(110, 231, 183, 255))
    d.text((x + pad + 46, y + 116), "Đang sẵn sàng · 0 cần VPS", font=f_sm, fill=(220, 252, 231, 235))

    # Action buttons
    btns = [
        ("Xuất & Thiết lập Loopback.conf (0 cần VPS)", (88, 108, 210, 245), highlight == "export"),
        ("Kiểm tra kết nối 10.7.0.1", (255, 255, 255, 34), highlight == "renew"),
        ("Gia hạn ngay (+7 ngày)", (24, 165, 114, 245), highlight == "renew"),
    ]
    by = y + 170
    for label, col, hi in btns:
        bh = 62
        draw_rounded_card(
            base,
            (x + pad, by, x + w - pad, by + bh),
            16,
            col,
            (255, 255, 255, 220) if hi else (255, 255, 255, 40),
            3 if hi else 1,
        )
        d = ImageDraw.Draw(base)
        bb = d.textbbox((0, 0), label, font=f_btn)
        tw, th = bb[2] - bb[0], bb[3] - bb[1]
        d.text((x + (w - tw) // 2, by + (bh - th) // 2 - 2), label, font=f_btn, fill=(255, 255, 255, 255))
        by += bh + 16

    d = ImageDraw.Draw(base)
    d.text((x + pad, y + h - 38), "Ưu tiên: LocalDevVPN › WireGuard · iOS 15–16.6.1", font=f_sm, fill=(180, 208, 206, 200))


def compose_16x9(sc: dict, total_scenes: int) -> Image.Image:
    sid = sc["id"]
    # Scene 2 reuses the verified high-craft keynote banner directly (clean, iconic!)
    if sid == 2 and (ART / "art_hero_banner.jpg").exists():
        img = Image.open(ART / "art_hero_banner.jpg").convert("RGBA").resize((1920, 1080), Image.Resampling.LANCZOS)
        # Subtle bottom gradient so burn-in subtitle reads cleanly over footer
        grad = Image.new("RGBA", (1920, 1080), (0, 0, 0, 0))
        gd = ImageDraw.Draw(grad)
        for y in range(900, 1080):
            a = int(170 * ((y - 900) / 180.0))
            gd.line([(0, y), (1920, y)], fill=(5, 11, 13, a))
        img.alpha_composite(grad)
        return img.convert("RGB")

    bg = Image.open(ART / ART_MAP[sid]).convert("RGBA").resize((1920, 1080), Image.Resampling.LANCZOS)
    draw_left_scrim(bg, stop_x=1220, max_alpha=232)

    accent_dark, accent_light = ACCENTS[sc["accent"]]
    d = ImageDraw.Draw(bg)

    # Top-right subtle progress pill
    step_lbl = f"DOPAMINE-S v3.0.13-s16  ·  {sid} / {total_scenes}"
    f_step = load_font(FONT_SEMI, 22)
    sb = d.textbbox((0, 0), step_lbl, font=f_step)
    sw = sb[2] - sb[0] + 44
    draw_rounded_card(bg, (1920 - sw - 64, 46, 1920 - 64, 92), 23, (12, 24, 27, 205), (255, 255, 255, 45), 1)
    d = ImageDraw.Draw(bg)
    d.text((1920 - sw - 42, 55), step_lbl, font=f_step, fill=(210, 232, 228, 240))

    # Tag pill top-left
    f_tag = load_font(FONT_BOLD, 24)
    tb = d.textbbox((0, 0), sc["tag"], font=f_tag)
    tw = tb[2] - tb[0] + 48
    draw_rounded_card(
        bg,
        (96, 86, 96 + tw, 138),
        26,
        (*accent_dark, 52),
        (*accent_light, 200),
        2,
    )
    d = ImageDraw.Draw(bg)
    d.text((120, 96), sc["tag"], font=f_tag, fill=(*accent_light, 255))

    # Big headline (wrapped max width 960px)
    f_title = load_font(FONT_BOLD, 62)
    title_lines = wrap_text(d, sc["title"], f_title, 960)
    ty = 172
    for line in title_lines:
        d.text((96, ty), line, font=f_title, fill=(255, 255, 255, 255))
        ty += 76

    # Accent underline bar
    draw_rounded_card(bg, (96, ty + 10, 236, ty + 18), 4, (*accent_light, 235), (*accent_light, 235), 0)

    # Glass bullet cards
    f_bul = load_font(FONT_SEMI, 30)
    f_num = load_font(FONT_BOLD, 24)
    cy = ty + 48
    card_w = 960
    for idx, btext in enumerate(sc["bullets"], start=1):
        blines = wrap_text(d, btext, f_bul, card_w - 110)
        ch = max(84, 34 + len(blines) * 40)
        draw_rounded_card(
            bg,
            (96, cy, 96 + card_w, cy + ch),
            20,
            (15, 30, 34, 210),
            (*accent_light, 95) if idx == 1 else (255, 255, 255, 42),
            2 if idx == 1 else 1,
        )
        # Number circle badge
        bx0, by0 = 120, cy + (ch - 44) // 2
        draw_rounded_card(bg, (bx0, by0, bx0 + 44, by0 + 44), 12, (*accent_dark, 180), (*accent_light, 220), 2)
        d = ImageDraw.Draw(bg)
        nb = d.textbbox((0, 0), f"0{idx}", font=f_num)
        d.text((bx0 + (44 - (nb[2] - nb[0])) // 2, by0 + 7), f"0{idx}", font=f_num, fill=(255, 255, 255, 255))

        ly = cy + (ch - len(blines) * 40) // 2 - 2
        for bl in blines:
            d.text((184, ly), bl, font=f_bul, fill=(238, 246, 244, 250))
            ly += 40
        cy += ch + 20

    # Scene 3 adds the authentic Laptop USB Installer CMD terminal on the right half
    if sid == 3:
        draw_laptop_cmd_widget(bg, x=1112, y=200, w=744, compact=False)
    # Scene 5 adds the authentic Dopamine-S UI card on the right half so viewers recognize the exact green status & buttons
    elif sid == 5:
        draw_dopamine_ui_widget(bg, x=1160, y=220, w=660, highlight="ready")

    return bg.convert("RGB")


def compose_9x16(sc: dict, total_scenes: int) -> Image.Image:
    sid = sc["id"]
    src = Image.open(ART / ART_MAP[sid]).convert("RGBA")
    # Place the right-half 3D hero visual cleanly centered in the upper artwork showcase of 1080x1920
    # Crop the right 62% of the 16:9 artwork (where the 3D subject lives) and fit it into the upper 1080x1100 band
    sw, sh = src.size
    crop = src.crop((int(sw * 0.36), 0, sw, sh))
    bg = Image.new("RGBA", (1080, 1920), (7, 17, 19, 255))
    # Resize crop to fill width 1080 nicely
    scale = 1080.0 / crop.width
    nh = int(round(crop.height * scale))
    hero_top = crop.resize((1080, nh), Image.Resampling.LANCZOS)
    bg.paste(hero_top, (0, 120))

    # Soft radial emerald glow behind lower content
    draw_vertical_scrim(bg)
    accent_dark, accent_light = ACCENTS[sc["accent"]]
    d = ImageDraw.Draw(bg)

    # Top header bar (safe below status bar/Reels top)
    hdr = f"DOPAMINE-S & ROOTHIDE · v3.0.13-s16   ({sid}/{total_scenes})"
    f_hdr = load_font(FONT_SEMI, 25)
    hb = d.textbbox((0, 0), hdr, font=f_hdr)
    hw = hb[2] - hb[0] + 48
    draw_rounded_card(bg, ((1080 - hw) // 2, 74, (1080 + hw) // 2, 124), 25, (12, 24, 27, 215), (255, 255, 255, 50), 1)
    d = ImageDraw.Draw(bg)
    d.text(((1080 - (hb[2] - hb[0])) // 2, 83), hdr, font=f_hdr, fill=(215, 236, 232, 245))

    # On Scene 3, overlay the crisp Laptop CMD installer widget in the upper visual area
    if sid == 3:
        draw_laptop_cmd_widget(bg, x=88, y=156, w=904, compact=True)
        content_y = 668
    # On Scene 5, overlay the crisp Dopamine-S UI widget in the upper visual area
    elif sid == 5:
        draw_dopamine_ui_widget(bg, x=140, y=165, w=800, highlight="ready")
        content_y = 690
    else:
        content_y = 740

    # Tag pill
    f_tag = load_font(FONT_BOLD, 26)
    tb = d.textbbox((0, 0), sc["tag"], font=f_tag)
    tw = tb[2] - tb[0] + 52
    draw_rounded_card(
        bg,
        (68, content_y, 68 + tw, content_y + 56),
        28,
        (*accent_dark, 64),
        (*accent_light, 220),
        2,
    )
    d = ImageDraw.Draw(bg)
    d.text((94, content_y + 11), sc["tag"], font=f_tag, fill=(*accent_light, 255))

    # Big title
    f_title = load_font(FONT_BOLD, 56)
    title_lines = wrap_text(d, sc["title"], f_title, 944)
    ty = content_y + 82
    for line in title_lines:
        d.text((68, ty), line, font=f_title, fill=(255, 255, 255, 255))
        ty += 68

    draw_rounded_card(bg, (68, ty + 10, 210, ty + 18), 4, (*accent_light, 240), (*accent_light, 240), 0)

    # Glass cards (stopping above y=1600 to keep bottom 320px 100% clear for ASS subtitles + Reels UI!)
    f_bul = load_font(FONT_SEMI, 30)
    f_num = load_font(FONT_BOLD, 24)
    cy = ty + 42
    card_w = 944
    for idx, btext in enumerate(sc["bullets"], start=1):
        blines = wrap_text(d, btext, f_bul, card_w - 110)
        ch = max(88, 34 + len(blines) * 40)
        draw_rounded_card(
            bg,
            (68, cy, 68 + card_w, cy + ch),
            22,
            (15, 30, 34, 220),
            (*accent_light, 110) if idx == 1 else (255, 255, 255, 45),
            2 if idx == 1 else 1,
        )
        bx0, by0 = 92, cy + (ch - 46) // 2
        draw_rounded_card(bg, (bx0, by0, bx0 + 46, by0 + 46), 13, (*accent_dark, 185), (*accent_light, 225), 2)
        d = ImageDraw.Draw(bg)
        nb = d.textbbox((0, 0), f"0{idx}", font=f_num)
        d.text((bx0 + (46 - (nb[2] - nb[0])) // 2, by0 + 8), f"0{idx}", font=f_num, fill=(255, 255, 255, 255))

        ly = cy + (ch - len(blines) * 40) // 2 - 2
        for bl in blines:
            d.text((156, ly), bl, font=f_bul, fill=(240, 248, 246, 252))
            ly += 40
        cy += ch + 18

    return bg.convert("RGB")


def main() -> None:
    scenes = json.loads((WORK / "script_vi.json").read_text(encoding="utf-8"))
    total = len(scenes)
    for sc in scenes:
        sid = sc["id"]
        s16 = compose_16x9(sc, total)
        p16 = OUT_16X9 / f"scene_{sid:02d}.jpg"
        s16.save(p16, quality=94, subsampling=0)

        s9 = compose_9x16(sc, total)
        p9 = OUT_9X16 / f"scene_{sid:02d}.jpg"
        s9.save(p9, quality=94, subsampling=0)
        print(f"Composed scene_{sid:02d}: 16x9={s16.size}, 9x16={s9.size}")


if __name__ == "__main__":
    main()
