"""Turn GitOcean artwork (square JPG with a rounded card) into a macOS app icon.

macOS icon grid: 1024x1024 canvas, 824x824 rounded-square body at (100, 100) with a corner
radius of ~185 px, plus a soft drop shadow inside the canvas. Also writes an in-app logo
(the body only, transparent corners).

Usage:
  python3 -I from_artwork.py SOURCE.jpg OUT_DIR NAME LEFT TOP RIGHT BOTTOM [light|dark]
  -> OUT_DIR/NAME-1024.png and OUT_DIR/NAME-logo-256.png

Current artwork:
  light: artwork-icon.jpg       199 199 825 825 light
  dark:  artwork-icon-dark.jpg  167 167 858 858 dark
"""
import os
import sys

from PIL import Image, ImageChops, ImageDraw, ImageFilter

src, out_dir, name = sys.argv[1], sys.argv[2], sys.argv[3]
box = tuple(int(v) for v in sys.argv[4:8])
tone = sys.argv[8] if len(sys.argv) > 8 else "light"
os.makedirs(out_dir, exist_ok=True)

CANVAS, BODY, OFFSET, RADIUS, SS = 1024, 824, 100, 185, 4

art = Image.open(src).convert("RGB").crop(box).resize((BODY, BODY), Image.LANCZOS)


def rounded_mask(size, radius):
    big = Image.new("L", (size * SS, size * SS), 0)
    ImageDraw.Draw(big).rounded_rectangle((0, 0, size * SS - 1, size * SS - 1), radius * SS, fill=255)
    return big.resize((size, size), Image.LANCZOS)


mask = rounded_mask(BODY, RADIUS)
body = art.convert("RGBA")
body.putalpha(mask)

# Hairline rim so the icon reads on any background: dark rim on the light icon,
# light rim on the dark one.
rim_rgb, rim_alpha = ((15, 23, 42), 34) if tone == "light" else ((255, 255, 255), 26)
rim = Image.new("RGBA", (BODY, BODY), rim_rgb + (0,))
ring = mask.copy()
ring.paste(0, (2, 2), rounded_mask(BODY - 4, RADIUS - 2))
rim.putalpha(ImageChops.multiply(ring, Image.new("L", (BODY, BODY), rim_alpha)))
body = Image.alpha_composite(body, rim)

canvas = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
shadow_alpha = Image.new("L", (CANVAS, CANVAS), 0)
shadow_alpha.paste(mask.point(lambda a: a * 0.32), (OFFSET, OFFSET + 10))
shadow = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
shadow.putalpha(shadow_alpha.filter(ImageFilter.GaussianBlur(14)))
canvas = Image.alpha_composite(canvas, shadow)
canvas.alpha_composite(body, (OFFSET, OFFSET))

canvas.save(os.path.join(out_dir, f"{name}-1024.png"))
body.resize((128, 128), Image.LANCZOS).save(os.path.join(out_dir, f"{name}-logo-128.png"), optimize=True)
print("wrote", f"{name}-1024.png", f"{name}-logo-128.png")
