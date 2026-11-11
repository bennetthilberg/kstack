#!/bin/sh
set -eu
if [ "$#" -ne 3 ]; then
    echo "Usage: $0 mockup.png render.png output.png" >&2
    exit 2
fi
exec python3 - "$@" <<'PY'
import sys
from PIL import Image

with Image.open(sys.argv[1]) as mockup, Image.open(sys.argv[2]) as render:
    pair = Image.new("L", (mockup.width + render.width, max(mockup.height, render.height)), 119)
    pair.paste(mockup.convert("L"), (0, 0))
    pair.paste(render.convert("L"), (mockup.width, 0))
    pair.save(sys.argv[3])
PY
