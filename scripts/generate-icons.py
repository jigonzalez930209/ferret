#!/usr/bin/env python3
"""Generate cross-platform Ferret app icons (PNG, Windows ICO, macOS ICNS) using Pillow."""
import io
import os
import struct
from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
S = 1024  # supersampled master size


def pt(x, y):
    return (x * S / 512.0, y * S / 512.0)


def poly(draw, pts, fill):
    draw.polygon([pt(x, y) for x, y in pts], fill=fill)


def render_master() -> Image.Image:
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

    # Gradient squircle background
    bg = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    px = bg.load()
    for y in range(S):
        for x in range(S):
            t = (x + y) / (2.0 * S)
            r = int(15 + (30 - 15) * t)
            g = int(23 + (58 - 23) * t)
            b = int(42 + (138 - 42) * t)
            px[x, y] = (r, g, b, 255)

    mask = Image.new("L", (S, S), 0)
    mdraw = ImageDraw.Draw(mask)
    m = int(24 * S / 512.0)
    rad = int(108 * S / 512.0)
    mdraw.rounded_rectangle([m, m, S - m, S - m], radius=rad, fill=255)
    img.paste(bg, (0, 0), mask)

    draw = ImageDraw.Draw(img, "RGBA")

    # Subtle rim
    rm = int(28 * S / 512.0)
    rrad = int(104 * S / 512.0)
    draw.rounded_rectangle([rm, rm, S - rm, S - rm], radius=rrad, outline=(56, 189, 248, 175), width=int(6 * S / 512.0))

    # Disk-usage ring arcs behind emblem
    cx, cy = pt(256, 264)
    r1 = 176 * S / 512.0
    for start, end in [(20, 125), (155, 235), (275, 345)]:
        draw.arc([cx - r1, cy - r1, cx + r1, cy + r1], start=start, end=end, fill=(56, 189, 248, 46), width=int(14 * S / 512.0))
    r2 = 148 * S / 512.0
    for start, end in [(45, 165), (205, 310)]:
        draw.arc([cx - r2, cy - r2, cx + r2, cy + r2], start=start, end=end, fill=(129, 140, 248, 52), width=int(8 * S / 512.0))

    # Ears
    poly(draw, [(118, 196), (138, 104), (208, 154)], (226, 232, 240, 255))
    poly(draw, [(134, 182), (146, 126), (188, 156)], (30, 41, 59, 255))
    poly(draw, [(394, 196), (374, 104), (304, 154)], (226, 232, 240, 255))
    poly(draw, [(378, 182), (366, 126), (324, 156)], (30, 41, 59, 255))

    # Head
    poly(draw, [(256, 136), (376, 204), (390, 286), (256, 396), (122, 286), (136, 204)], (244, 247, 251, 255))
    poly(draw, [(122, 286), (184, 296), (256, 396)], (148, 163, 184, 115))
    poly(draw, [(390, 286), (328, 296), (256, 396)], (148, 163, 184, 115))

    # Bandit mask
    poly(draw, [(136, 216), (226, 232), (246, 262), (198, 278), (130, 256)], (15, 23, 42, 255))
    poly(draw, [(376, 216), (286, 232), (266, 262), (314, 278), (382, 256)], (15, 23, 42, 255))
    poly(draw, [(226, 232), (286, 232), (266, 262), (246, 262)], (30, 41, 59, 255))

    # Cyan eyes + highlights
    for ex, ey in [(186, 248), (326, 248)]:
        cx_e, cy_e = pt(ex, ey)
        re = 16 * S / 512.0
        draw.ellipse([cx_e - re, cy_e - re, cx_e + re, cy_e + re], fill=(56, 189, 248, 255))
        cx_h, cy_h = pt(ex + 4, ey - 4)
        rh = 6 * S / 512.0
        draw.ellipse([cx_h - rh, cy_h - rh, cx_h + rh, cy_h + rh], fill=(248, 250, 252, 255))

    # Snout & amber nose
    poly(draw, [(236, 282), (276, 282), (264, 334), (248, 334)], (226, 232, 240, 255))
    poly(draw, [(234, 328), (278, 328), (256, 356)], (245, 158, 11, 255))
    poly(draw, [(242, 331), (264, 331), (256, 340)], (253, 230, 138, 180))

    return img


def write_icns(master: Image.Image, path: str):
    chunks = []
    for ostype, size in [(b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)]:
        buf = io.BytesIO()
        resized = master if size == S else master.resize((size, size), Image.Resampling.LANCZOS)
        resized.save(buf, format="PNG")
        data = buf.getvalue()
        chunks.append(ostype + struct.pack(">I", len(data) + 8) + data)
    body = b"".join(chunks)
    with open(path, "wb") as f:
        f.write(b"icns" + struct.pack(">I", len(body) + 8) + body)


def main():
    master = render_master()

    # Runtime icon for eframe/winit
    icon_256 = master.resize((256, 256), Image.Resampling.LANCZOS)
    icon_256.save(os.path.join(ROOT, "assets", "icon-256.png"), format="PNG")

    # Linux hicolor PNGs
    linux_icons_dir = os.path.join(ROOT, "packaging", "linux", "icons")
    os.makedirs(linux_icons_dir, exist_ok=True)
    for size in (32, 64, 128, 256, 512):
        resized = master.resize((size, size), Image.Resampling.LANCZOS)
        resized.save(os.path.join(linux_icons_dir, f"{size}.png"), format="PNG")

    # Windows multi-size ICO
    win_dir = os.path.join(ROOT, "packaging", "windows")
    os.makedirs(win_dir, exist_ok=True)
    master.save(
        os.path.join(win_dir, "ferret.ico"),
        format="ICO",
        sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )

    # macOS ICNS
    mac_dir = os.path.join(ROOT, "packaging", "macos")
    os.makedirs(mac_dir, exist_ok=True)
    write_icns(master, os.path.join(mac_dir, "ferret.icns"))
    print("Generated all icons successfully.")


if __name__ == "__main__":
    main()
