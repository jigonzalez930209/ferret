#!/usr/bin/env python3
"""Draws Ferret's icon: a folder with the face of a ferret, that is understood at the size of
a taskbar. The shapes are here once; from them come `logo.svg`, the PNGs, the Windows ICO and
the macOS ICNS. Needs Pillow."""
import io
import os
import struct
from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
S = 2048  # supersampled master size

# In a square of 512, from back to front: (kind, color, numbers).
#   rect: x, y, width, height, radius · poly: points · circle: x, y, radius
SHAPES = [
    # The folder: its back with the tab, and the front.
    ("rect", "#1D4ED8", (16, 60, 220, 160, 40)),
    ("rect", "#1D4ED8", (16, 104, 480, 352, 48)),
    ("rect", "#3B82F6", (16, 150, 480, 318, 48)),
    # Ears.
    ("circle", "#FFF7ED", (142, 176, 58)),
    ("circle", "#FFF7ED", (370, 176, 58)),
    ("circle", "#7C2D12", (142, 178, 30)),
    ("circle", "#7C2D12", (370, 178, 30)),
    # Head, and the mask of a ferret.
    ("poly", "#FFF7ED", [(256, 138), (372, 172), (414, 280), (346, 390), (256, 436), (166, 390), (98, 280), (140, 172)]),
    ("poly", "#431407", [(104, 266), (150, 212), (232, 236), (256, 262), (280, 236), (362, 212), (408, 266), (366, 338), (296, 334), (256, 296), (216, 334), (146, 338)]),
    # Eyes and nose.
    ("circle", "#FFFFFF", (178, 280, 27)),
    ("circle", "#FFFFFF", (334, 280, 27)),
    ("circle", "#0F172A", (182, 282, 14)),
    ("circle", "#0F172A", (330, 282, 14)),
    ("poly", "#431407", [(222, 366), (290, 366), (256, 404)]),
]


def render_master() -> Image.Image:
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    k = S / 512.0
    for kind, color, n in SHAPES:
        if kind == "rect":
            x, y, w, h, r = (v * k for v in n)
            draw.rounded_rectangle([x, y, x + w, y + h], radius=r, fill=color)
        elif kind == "circle":
            x, y, r = (v * k for v in n)
            draw.ellipse([x - r, y - r, x + r, y + r], fill=color)
        else:
            draw.polygon([(x * k, y * k) for x, y in n], fill=color)
    return img


def svg() -> str:
    out = ['<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">']
    for kind, color, n in SHAPES:
        if kind == "rect":
            x, y, w, h, r = n
            out.append(f'  <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" fill="{color}"/>')
        elif kind == "circle":
            x, y, r = n
            out.append(f'  <circle cx="{x}" cy="{y}" r="{r}" fill="{color}"/>')
        else:
            points = " ".join(f"{x},{y}" for x, y in n)
            out.append(f'  <polygon points="{points}" fill="{color}"/>')
    return "\n".join(out + ["</svg>", ""])


def resized(master: Image.Image, size: int) -> Image.Image:
    return master.resize((size, size), Image.Resampling.LANCZOS)


def write_icns(master: Image.Image, path: str):
    chunks = []
    for ostype, size in [(b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)]:
        buf = io.BytesIO()
        resized(master, size).save(buf, format="PNG")
        data = buf.getvalue()
        chunks.append(ostype + struct.pack(">I", len(data) + 8) + data)
    body = b"".join(chunks)
    with open(path, "wb") as f:
        f.write(b"icns" + struct.pack(">I", len(body) + 8) + body)


def main():
    master = render_master()
    for place in (("assets",), ("docs", "public")):
        with open(os.path.join(ROOT, *place, "logo.svg"), "w", encoding="utf-8") as f:
            f.write(svg())

    # Runtime icon for eframe/winit
    resized(master, 256).save(os.path.join(ROOT, "assets", "icon-256.png"), format="PNG")

    # Linux hicolor PNGs
    linux_icons_dir = os.path.join(ROOT, "packaging", "linux", "icons")
    os.makedirs(linux_icons_dir, exist_ok=True)
    for size in (32, 64, 128, 256, 512):
        resized(master, size).save(os.path.join(linux_icons_dir, f"{size}.png"), format="PNG")

    # Windows multi-size ICO: those of the taskbar at each scale too.
    win_dir = os.path.join(ROOT, "packaging", "windows")
    os.makedirs(win_dir, exist_ok=True)
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    images = [resized(master, s) for s in sizes]
    images[-1].save(
        os.path.join(win_dir, "ferret.ico"),
        format="ICO",
        sizes=[(s, s) for s in sizes],
        append_images=images[:-1],
    )

    # macOS ICNS
    mac_dir = os.path.join(ROOT, "packaging", "macos")
    os.makedirs(mac_dir, exist_ok=True)
    write_icns(master, os.path.join(mac_dir, "ferret.icns"))
    print("Generated all icons successfully.")


if __name__ == "__main__":
    main()
