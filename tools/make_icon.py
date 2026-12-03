"""Generate Portside's terminal-cat icon.

Run with Pillow installed:
    python tools/make_icon.py

Outputs assets/portside-icon.png (1024) and assets/portside.ico with the sizes
Windows uses for the taskbar, Explorer and Alt-Tab.
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
S = 1024
BG = "#0c0c10"
PANEL = "#15151c"
ACCENT = "#93a8ff"
ACCENT_SOFT = "#c3d0ff"
INK = "#0c0c10"


def rounded(draw, box, radius, fill):
    draw.rounded_rectangle(box, radius=radius, fill=fill)


def main():
    ASSETS.mkdir(exist_ok=True)
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    # Terminal tile.
    rounded(draw, (16, 16, S - 16, S - 16), 150, BG)
    draw.rounded_rectangle((16, 16, S - 16, S - 16), radius=150, outline="#24242e", width=10)

    # Cat head silhouette: ears + rounded skull.
    left_ear = [(120, 300), (176, 115), (350, 270)]
    right_ear = [(904, 300), (848, 115), (674, 270)]
    draw.polygon(left_ear, fill=ACCENT)
    draw.polygon(right_ear, fill=ACCENT)
    rounded(draw, (120, 240, 904, 860), 255, ACCENT)

    # Inner ears.
    draw.polygon([(206, 286), (218, 196), (300, 286)], fill=PANEL)
    draw.polygon([(818, 286), (806, 196), (724, 286)], fill=PANEL)

    # Eyes: two dark terminal dots with a small glint.
    for cx in (346, 678):
        draw.ellipse((cx - 62, 478 - 62, cx + 62, 478 + 62), fill=INK)
        draw.ellipse((cx - 22, 450 - 22, cx + 10, 450 + 10), fill=ACCENT_SOFT)

    # ASCII-style caret nose and a small w mouth.
    draw.line([(512, 592), (454, 662)], fill=INK, width=30)
    draw.line([(512, 592), (570, 662)], fill=INK, width=30)
    draw.line([(512, 662), (512, 700)], fill=INK, width=26)
    draw.arc((432, 640, 592, 774), 20, 160, fill=INK, width=26)

    # Whiskers outside the head.
    for y, dx in [(590, 0), (674, -30), (758, -60)]:
        draw.line([(70, y), (258, y + dx)], fill=ACCENT_SOFT, width=16)
        draw.line([(954, y), (766, y + dx)], fill=ACCENT_SOFT, width=16)

    img.save(ASSETS / "portside-icon.png", "PNG")
    img.save(
        ASSETS / "portside.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    print(f"wrote {ASSETS / 'portside-icon.png'}")
    print(f"wrote {ASSETS / 'portside.ico'}")


if __name__ == "__main__":
    main()
