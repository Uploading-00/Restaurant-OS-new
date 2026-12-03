#!/usr/bin/env python3
"""Generate the final Tauri app icons (dark plate + fork/knife glyph).

Produces the PNG set Tauri needs, a Windows .ico, a 1024×1024 master and —
on macOS — a real .icns bundle icon. Paths are relative to this repository,
so the script runs on any checkout (Phase 10 packaging).

Usage:
    python3 scripts/generate_icons.py
"""
import os
import shutil
import subprocess
import tempfile

from PIL import Image, ImageDraw

PLATE = (11, 15, 20, 255)        # --ros-bg
ACCENT = (61, 139, 253, 255)     # --ros-primary
ACCENT_ADMIN = (47, 191, 113, 255)

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def make_icon(size: int, accent) -> Image.Image:
    img = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = size
    # rounded dark plate
    d.rounded_rectangle([0, 0, s - 1, s - 1], radius=int(s * 0.22), fill=PLATE)
    # circle ring (plate)
    m = s * 0.18
    d.ellipse([m, m, s - m, s - m], outline=accent, width=max(2, int(s * 0.055)))
    # fork & knife strokes
    lw = max(2, int(s * 0.05))
    cx = s * 0.42
    d.line([cx, s * 0.32, cx, s * 0.68], fill=accent, width=lw)
    d.line([cx - s * 0.07, s * 0.32, cx - s * 0.07, s * 0.44], fill=accent, width=lw)
    d.line([cx + s * 0.07, s * 0.32, cx + s * 0.07, s * 0.44], fill=accent, width=lw)
    kx = s * 0.62
    d.line([kx, s * 0.32, kx, s * 0.68], fill=accent, width=lw)
    d.arc([kx - s * 0.02, s * 0.30, kx + s * 0.09, s * 0.47], start=270, end=90, fill=accent, width=lw)
    return img


def write_icns(icon_dir: str, accent) -> bool:
    """macOS .icns via iconutil (silently skipped on other platforms)."""
    if not shutil.which('iconutil'):
        return False
    sizes = {
        'icon_16x16.png': 16, 'icon_16x16@2x.png': 32,
        'icon_32x32.png': 32, 'icon_32x32@2x.png': 64,
        'icon_128x128.png': 128, 'icon_128x128@2x.png': 256,
        'icon_256x256.png': 256, 'icon_256x256@2x.png': 512,
        'icon_512x512.png': 512, 'icon_512x512@2x.png': 1024,
    }
    with tempfile.TemporaryDirectory() as tmp:
        iconset = os.path.join(tmp, 'icon.iconset')
        os.makedirs(iconset)
        for name, size in sizes.items():
            make_icon(size, accent).save(os.path.join(iconset, name))
        try:
            subprocess.run(
                ['iconutil', '-c', 'icns', iconset, '-o', os.path.join(icon_dir, 'icon.icns')],
                check=True, capture_output=True,
            )
            return True
        except subprocess.CalledProcessError:
            return False


def write_set(out_dir: str, accent) -> None:
    os.makedirs(out_dir, exist_ok=True)
    for size, name in [(32, '32x32.png'), (128, '128x128.png'), (256, '128x128@2x.png'), (1024, 'icon.png')]:
        make_icon(size, accent).save(os.path.join(out_dir, name))
    # .ico (Windows) from 256
    make_icon(256, accent).save(os.path.join(out_dir, 'icon.ico'), sizes=[(256, 256), (128, 128), (64, 64), (32, 32)])
    icns = write_icns(out_dir, accent)
    print(f'icons written to {out_dir}' + (' (incl. icon.icns)' if icns else ' (no iconutil: .icns skipped)'))


if __name__ == '__main__':
    write_set(os.path.join(ROOT, 'apps', 'pos', 'src-tauri', 'icons'), ACCENT)
    write_set(os.path.join(ROOT, 'apps', 'admin', 'src-tauri', 'icons'), ACCENT_ADMIN)
