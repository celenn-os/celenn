#!/usr/bin/bash
# Rebuild the Sterenn OS wallpapers from their sources.
# Needs python3 with numpy, pillow and scipy, and node with playwright.
set -euo pipefail
cd "$(dirname "$0")"
out=../../system_files/usr/share/backgrounds/sterenn

# The logo scene: the website's header image, not in the image (kept for later)
python3 sky.py
python3 foreground.py
node render.js
python3 compose.py dark sterenn-logo-scene.jpg

# A planetary system, over the same sky (the default until 2026-11)
python3 orbits.py "${out}/sterenn-orbits.jpg"

# Waves of light
python3 concept.py waves concept.svg
node render.js concept.svg concept.png
python3 compose.py concept "${out}/sterenn-waves.jpg" concept.png

# Shader wallpapers (GLSL, rendered with headless Chromium): a comet, a
# crescent planet and its moon, the Milky Way above a planet, a spiral, a
# galaxy, a nebula, orbit lines, a ringed planet and an eclipse (shader
# name:file name; the file names set the order in COSMIC Settings)
for pair in comet:comet crescent:crescent milky-way:milky-way spiral:deep-spiral galaxy:galaxy \
        nebula:gas-veils orbit-lines:line-orbits ringed-planet:ringed-planet \
        eclipse:eclipse; do
    name="${pair%%:*}"
    node shaders/render.js "${name}" "${name}.png"
    python3 -c 'import sys; from PIL import Image; Image.open(sys.argv[1]).convert("RGB").save(sys.argv[2], quality=90, optimize=True)' \
        "${name}.png" "${out}/sterenn-${pair#*:}.jpg"
    rm -f "${name}.png"
done
# The logo mark, its orbit echoing outwards, the name in a corner (the
# default until Sterenn OS Polaris)
SHADER_DEFINES="$(python3 logo_mark.py --defines)" node shaders/render.js echoes echoes.png
python3 logo_mark.py echoes.png "${out}/sterenn-arcs.jpg" corner
rm -f echoes.png

# The default: the wallpaper of each release, its star and constellation on a
# sky chart (release.py), up to the image's Fedora release
python3 release.py "${out}"

rm -f sky.png foreground.svg foreground.png concept.svg concept.png
