"""Compare two screenshots pixel by pixel (agent-window shots before and after a change).
Prints the size, the count of differing pixels and their bounding box, and writes an enlarged crop of both around
the differences side by side (left: first, right: second). Needs Pillow (`pip install pillow`).

Usage: python bench/speed/imgdiff.py before.png after.png out.png [scale]
"""

import sys

from PIL import Image, ImageChops


def main(argv):
    """Compare argv[0] with argv[1]; write the side-by-side crop to argv[2] (scale argv[3], default 4)."""
    if len(argv) < 3:
        print(__doc__)
        return 1
    a = Image.open(argv[0]).convert("RGB")
    b = Image.open(argv[1]).convert("RGB")
    scale = int(argv[3]) if len(argv) > 3 else 4
    diff = ImageChops.difference(a, b)
    box = diff.getbbox()
    pixels = diff.get_flattened_data() if hasattr(diff, "get_flattened_data") else diff.getdata()  # Pillow 13+ / older
    count = sum(1 for p in pixels if p != (0, 0, 0))
    print(f"size {a.size}, differing pixels {count}, box {box}")
    if box:
        x0, y0, x1, y1 = box
        pad = 12
        crop = (max(0, x0 - pad), max(0, y0 - pad), min(a.width, x1 + pad), min(a.height, y1 + pad))
        ca, cb = a.crop(crop), b.crop(crop)
        w, h = ca.size
        out = Image.new("RGB", (w * 2 * scale + scale * 4, h * scale), (255, 0, 255))
        out.paste(ca.resize((w * scale, h * scale), Image.NEAREST), (0, 0))
        out.paste(cb.resize((w * scale, h * scale), Image.NEAREST), (w * scale + scale * 4, 0))
        out.save(argv[2])
        print(f"crop {crop} written to {argv[2]} (left: first, right: second)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
