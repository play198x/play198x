#!/usr/bin/env python3
"""Put the logo suite's Play tile on the Mac icon grid and render each size.

Usage: make.py path/to/play-icon-colour.svg (needs rsvg-convert)
"""
import json
import pathlib
import re
import subprocess
import sys

here = pathlib.Path(__file__).parent
tile = pathlib.Path(sys.argv[1]).read_text()
fill = re.search(r'<rect [^>]*fill="(#\w+)"', tile)[1]
monogram = re.search(r"<path [^>]*/>", tile)[0]
# Apple's grid: an 824-point rounded square centred on a 1024-point canvas.
svg = here / "play198x-mac.svg"
svg.write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><title>Play198x</title>'
    f'<rect x="100" y="100" width="824" height="824" rx="185" fill="{fill}"/>'
    f'<g transform="translate(100 100) scale(12.875)">{monogram}</g></svg>\n'
)
icons = here.parent / "Assets.xcassets/AppIcon.appiconset"
images = []
for points in (16, 32, 128, 256, 512):
    for scale in (1, 2):
        pixels = points * scale
        name = f"icon-{pixels}.png"
        subprocess.run(
            ["rsvg-convert", "-w", str(pixels), "-h", str(pixels), svg, "-o", icons / name], check=True
        )
        images.append(
            {"idiom": "mac", "size": f"{points}x{points}", "scale": f"{scale}x", "filename": name}
        )
(icons / "Contents.json").write_text(
    json.dumps({"images": images, "info": {"author": "xcode", "version": 1}}, indent=2) + "\n"
)
