# Generates the app icon (a map pin on a rounded square) in every size Tauri needs.
import sys
from PIL import Image, ImageDraw
out = sys.argv[1]
S = 1024
im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(im)
d.rounded_rectangle([40, 40, S - 40, S - 40], radius=220, fill=(18, 110, 130, 255))
cx, cy, r = S // 2, 430, 230
d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(255, 255, 255, 255))
d.polygon([(cx - 200, cy + 115), (cx + 200, cy + 115), (cx, 900)], fill=(255, 255, 255, 255))
d.ellipse([cx - 95, cy - 95, cx + 95, cy + 95], fill=(18, 110, 130, 255))
for name, size in [("icon.png", 512), ("128x128.png", 128), ("128x128@2x.png", 256), ("32x32.png", 32)]:
    im.resize((size, size), Image.LANCZOS).save(f"{out}/{name}")
im.resize((256, 256), Image.LANCZOS).save(f"{out}/icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
