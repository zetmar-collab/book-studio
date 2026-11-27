"""Generuje ikonę Book Studio (src-tauri/icons) i kafelki pakietu MSIX (msix/Assets).

    python -I msix/make_assets.py

Logo rysowane jest wektorowo w powiększeniu 4x i zmniejszane (gładkie krawędzie):
otwarta książka z łukiem słuchawek nad nią — papier, e-book i audiobook w jednym znaku.
"""
import os

from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "msix", "Assets")
ICONS = os.path.join(ROOT, "src-tauri", "icons")

BG = (27, 63, 50, 255)        # --color-binding
PAGE = (245, 248, 246, 255)   # --color-sheet
ACCENT = (141, 46, 43, 255)   # --color-stamp

#: (nazwa pliku, szerokość, wysokość, przezroczyste tło)
TILES = [
    ("Square44x44Logo.png", 44, 44, False),
    ("Square44x44Logo.targetsize-24_altform-unplated.png", 24, 24, True),
    ("Square44x44Logo.targetsize-32_altform-unplated.png", 32, 32, True),
    ("Square44x44Logo.targetsize-48_altform-unplated.png", 48, 48, True),
    ("Square44x44Logo.targetsize-256_altform-unplated.png", 256, 256, True),
    ("Square44x44Logo.targetsize-48.png", 48, 48, False),
    ("Square44x44Logo.targetsize-256.png", 256, 256, False),
    ("Square71x71Logo.png", 71, 71, False),
    ("Square150x150Logo.png", 150, 150, False),
    ("Square310x310Logo.png", 310, 310, False),
    ("Wide310x150Logo.png", 310, 150, False),
    ("StoreLogo.png", 50, 50, False),
    ("SplashScreen.png", 620, 300, False),
]


def draw_logo(draw: ImageDraw.ImageDraw, cx: float, cy: float, size: float, page=PAGE, accent=ACCENT) -> None:
    """Otwarta książka (dwie strony) i łuk słuchawek nad nią, wyśrodkowane w (cx, cy)."""
    s = size / 100.0
    top, bottom = cy - 8 * s, cy + 30 * s
    # strony: dwa czworokąty lekko opadające do grzbietu
    draw.polygon([(cx - 40 * s, top), (cx - 2 * s, top + 6 * s), (cx - 2 * s, bottom), (cx - 40 * s, bottom - 6 * s)], fill=page)
    draw.polygon([(cx + 40 * s, top), (cx + 2 * s, top + 6 * s), (cx + 2 * s, bottom), (cx + 40 * s, bottom - 6 * s)], fill=page)
    # linie tekstu na stronach
    for i in range(3):
        y = top + (12 + i * 7) * s
        draw.line([(cx - 33 * s, y), (cx - 9 * s, y + 3 * s)], fill=BG, width=max(1, round(2.2 * s)))
        draw.line([(cx + 33 * s, y), (cx + 9 * s, y + 3 * s)], fill=BG, width=max(1, round(2.2 * s)))
    # łuk słuchawek i muszle
    r = 34 * s
    width = max(2, round(7 * s))
    arc_cy = top + 4 * s
    draw.arc([cx - r, arc_cy - r, cx + r, arc_cy + r], 200, 340, fill=accent, width=width)
    for x in (cx - r * 0.94, cx + r * 0.94):
        draw.rounded_rectangle([x - 6 * s, arc_cy - 13 * s, x + 6 * s, arc_cy + 5 * s], radius=6 * s, fill=accent)


def render(w: int, h: int, transparent: bool, logo_share: float = 0.72) -> Image.Image:
    scale = 4
    img = Image.new("RGBA", (w * scale, h * scale), (0, 0, 0, 0) if transparent else BG)
    draw = ImageDraw.Draw(img)
    size = min(w, h) * scale * logo_share
    draw_logo(draw, w * scale / 2, h * scale / 2, size, page=PAGE if not transparent else (60, 110, 90, 255))
    return img.resize((w, h), Image.LANCZOS)


def main() -> None:
    os.makedirs(ASSETS, exist_ok=True)
    for name, w, h, transparent in TILES:
        share = 0.62 if w != h else 0.72
        render(w, h, transparent, share).save(os.path.join(ASSETS, name))
    # Ikony aplikacji (okno, pasek zadań, instalator): zaokrąglony kwadrat.
    big = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    ImageDraw.Draw(big).rounded_rectangle([0, 0, 1023, 1023], radius=200, fill=BG)
    draw_logo(ImageDraw.Draw(big), 512, 512, 1024 * 0.74)
    for size, name in [(32, "32x32.png"), (128, "128x128.png"), (256, "icon-256.png")]:
        big.resize((size, size), Image.LANCZOS).save(os.path.join(ICONS, name))
    big.resize((256, 256), Image.LANCZOS).save(
        os.path.join(ICONS, "icon.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)]
    )
    print("Zapisano kafelki w", ASSETS, "i ikony w", ICONS)


if __name__ == "__main__":
    main()
