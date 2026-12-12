#!/usr/bin/env python3
"""Compare a gallery specimen with its mockup draft: renders both at the same size and writes one PNG:
the real egui rendering on top, the mockup in the middle, the difference at the bottom (brighter = further off).

    python3 deskkit/mockup/compare.py "item list" /abs/out.png [WxH]

Needs a built gallery (just deskkit::build-gallery, or any `just deskkit::shot`) and Chrome. Prints the mean per-pixel
difference (0 = identical); judge by the picture, text anti-aliasing alone gives a few percent."""
import subprocess, sys, tempfile
from pathlib import Path
from PIL import Image, ImageChops

if len(sys.argv) < 3: sys.exit(__doc__)
name, out = sys.argv[1], Path(sys.argv[2])
size = sys.argv[3] if len(sys.argv) > 3 else "900x420"
w, h = map(int, size.split("x"))
here = Path(__file__).resolve().parent
gallery = here.parents[1] / "target/release/gallery"
draft = name.lower().replace(" ", "-").replace("_", "-")
tmp = Path(tempfile.mkdtemp())
subprocess.run([gallery, "--shot", name, tmp / "egui.png", "--scale", "1.0", "--size", size], check=True, capture_output=True)
chrome = next(c for c in ("google-chrome-stable", "chromium", "google-chrome") if subprocess.run(["which", c], capture_output=True).returncode == 0)
subprocess.run([chrome, "--headless=new", "--disable-gpu", "--no-sandbox", "--hide-scrollbars", f"--window-size={w},{h + 100}",
                f"--screenshot={tmp / 'web.png'}", f"file://{here}/index.html?only={draft}&size={size}"], check=True, capture_output=True, timeout=60)
a = Image.open(tmp / "egui.png").convert("RGB")
b = Image.open(tmp / "web.png").convert("RGB").crop((0, 0, a.width, a.height))
d = ImageChops.difference(a, b).point(lambda v: min(255, v * 4))
mean = sum(sum(px) for px in ImageChops.difference(a, b).getdata()) / (a.width * a.height * 3)
sheet = Image.new("RGB", (a.width, a.height * 3 + 20), (90, 0, 90))
for i, im in enumerate((a, b, d)): sheet.paste(im, (0, i * (a.height + 10)))
sheet.save(out)
print(f"{name}: mean difference {mean:.2f} of 255 -> {out}")
