"""Cut the octopus mark out of a GitOcean wordmark image onto a transparent background.

Uses "color to alpha" against the flat background colour, so anti-aliased edges and glows
keep their colour instead of getting a white/navy fringe.

Usage: python3 -I cutout.py SOURCE.jpg OUT.png LEFT TOP RIGHT BOTTOM [SIZE]
  light: logo-wordmark.jpg       238 253 488 503
  dark:  logo-wordmark-dark.jpg  228 252 478 502
"""
import sys

import numpy as np
from PIL import Image

src, out = sys.argv[1], sys.argv[2]
box = tuple(int(v) for v in sys.argv[3:7])
size = int(sys.argv[7]) if len(sys.argv) > 7 else 256

img = np.asarray(Image.open(src).convert("RGB")).astype(np.float64)
bg = np.median(np.concatenate([img[:10, :10].reshape(-1, 3), img[-10:, -10:].reshape(-1, 3)]), axis=0)
crop = img[box[1]:box[3], box[0]:box[2]]

# per-channel alpha needed to reach the pixel from the background
up = np.where(crop > bg, (crop - bg) / np.maximum(255.0 - bg, 1e-6), 0.0)
down = np.where(crop < bg, (bg - crop) / np.maximum(bg, 1e-6), 0.0)
if bg.mean() < 128:
    # On a dark background nothing in the mark is darker than it: those pixels are JPEG
    # noise, and dividing by a small background value would amplify them into speckles.
    down = np.zeros_like(down)
alpha = np.clip(np.maximum(up, down).max(axis=2), 0.0, 1.0)
threshold = 0.05 if bg.mean() >= 128 else 0.09
alpha = np.where(alpha < threshold, 0.0, alpha)  # JPEG noise in the background
safe = np.maximum(alpha, 1e-6)[..., None]
color = np.clip(bg + (crop - bg) / safe, 0, 255)

rgba = np.dstack([color, alpha * 255.0]).round().astype(np.uint8)
Image.fromarray(rgba, "RGBA").resize((size, size), Image.LANCZOS).save(out, optimize=True)
print("wrote", out, "bg was", bg.round().tolist())
