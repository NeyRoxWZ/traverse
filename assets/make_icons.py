"""Génère les icônes Traverse à partir du logo (fond blanc).
Usage : python -I make_icons.py <logo> <dossier assets>"""
import sys
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw

src, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)

rgba = Image.open(src).convert("RGBA")
img0 = Image.new("RGBA", rgba.size, (255, 255, 255, 255))
img0.alpha_composite(rgba)
img0 = img0.convert("RGB")
# Marge blanche : le recadrage ne sort jamais de l'image.
img = Image.new("RGB", (img0.width + 800, img0.height + 800), (255, 255, 255))
img.paste(img0, (400, 400))

# "Encre" : à quel point un pixel s'éloigne du blanc (0 = fond, 255 = trait plein).
r, g, b = img.split()
darkest = ImageChops.darker(ImageChops.darker(r, g), b)
ink = darkest.point(lambda v: max(0, min(255, int((255 - v) * 1.35))))

# Recadrage carré autour du logo.
mask = ink.point(lambda v: 255 if v > 60 else 0)
x0, y0, x1, y1 = mask.getbbox()
side = max(x1 - x0, y1 - y0)
pad = int(side * 0.10)
cx, cy = (x0 + x1) // 2, (y0 + y1) // 2
half = side // 2 + pad
box = (cx - half, cy - half, cx + half, cy + half)
logo_rgb = img.crop(box)
logo_ink = ink.crop(box)


def mono(size: int) -> Image.Image:
    """Logo unicolore : noir + transparence (recoloré par l'appli)."""
    a = logo_ink.resize((size, size), Image.LANCZOS)
    m = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    m.putalpha(a)
    return m


def color_logo(size: int) -> Image.Image:
    """Logo couleur sur transparent (l'encre sert d'alpha, couleur dé-blanchie)."""
    a = logo_ink.resize((size, size), Image.LANCZOS)
    rgb = logo_rgb.resize((size, size), Image.LANCZOS)
    # Retire le voile blanc : c = (pixel - blanc*(1-alpha)) / alpha
    px_rgb, px_a = rgb.load(), a.load()
    res = Image.new("RGBA", (size, size))
    px = res.load()
    for y in range(size):
        for x in range(size):
            al = px_a[x, y] / 255
            if al < 0.02:
                px[x, y] = (0, 0, 0, 0)
                continue
            c = tuple(max(0, min(255, int((v - 255 * (1 - al)) / al))) for v in px_rgb[x, y])
            px[x, y] = (*c, px_a[x, y])
    return res


def app_icon(size: int, rounded: bool) -> Image.Image:
    """Carré blanc (coins arrondis pour Windows) + logo couleur."""
    s = size * 4  # sur-échantillonnage pour des bords nets
    bg = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(bg)
    radius = int(s * 0.22) if rounded else 0
    d.rounded_rectangle((0, 0, s - 1, s - 1), radius=radius, fill=(255, 255, 255, 255))
    bg = bg.resize((size, size), Image.LANCZOS)
    inner = int(size * 0.78)
    lg = color_logo(inner)
    off = (size - inner) // 2
    bg.alpha_composite(lg, (off, off))
    return bg


def raw(im: Image.Image, path: Path):
    path.write_bytes(im.convert("RGBA").tobytes())


# Barre des tâches / menu (unicolore).
raw(mono(32), out / "tray-32.rgba")
raw(mono(64), out / "tray-64.rgba")
mono(256).save(out / "logo-mono.png")

# Icône de fenêtre (réglages Windows) + .ico de l'exe.
raw(app_icon(64, True), out / "app-64.rgba")
win = app_icon(256, True)
win.save(out / "app-windows.png")
win.save(out / "traverse.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])

# Icône Mac : carré blanc plein (macOS arrondit lui-même).
app_icon(1024, False).save(out / "app-mac-1024.png")
color_logo(512).save(out / "logo-color.png")
print("ok", box)



