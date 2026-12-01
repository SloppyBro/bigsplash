"""Contact sheet from explicit image files: path|label ..."""
import sys
from PIL import Image, ImageDraw, ImageFont

OUT = sys.argv[1]
cols = int(sys.argv[2])
tiles = []
for arg in sys.argv[3:]:
    path, label = arg.split("|", 1)
    im = Image.open(path).convert("RGB").resize((960, 540))
    dr = ImageDraw.Draw(im)
    try:
        font = ImageFont.truetype("arial.ttf", 22)
    except OSError:
        font = ImageFont.load_default()
    dr.rectangle([0, 0, 960, 32], fill=(0, 0, 0))
    dr.text((8, 4), label, fill=(255, 255, 255), font=font)
    tiles.append(im)
rows = (len(tiles) + cols - 1) // cols
sheet = Image.new("RGB", (960 * cols, 540 * rows), (20, 20, 20))
for i, t in enumerate(tiles):
    sheet.paste(t, ((i % cols) * 960, (i // cols) * 540))
sheet.save(OUT, quality=88)
print(OUT, sheet.size)
