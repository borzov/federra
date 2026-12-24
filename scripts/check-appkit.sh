#!/bin/bash
set -euo pipefail
python3 - "${@:?Expected Mach-O executable paths}" <<'PY'
from pathlib import Path
import subprocess, sys

private = (b'_opaqueRectForWindowMoveWhenInTitlebar', b'_windowRestorationOptions',
           b'NSWindowRestorationOptions', b'_zoomFill:', b'_windowResizeNorthWestSouthEastCursor',
           b'_windowResizeNorthEastSouthWestCursor')
for path in sys.argv[1:]:
    data = Path(path).read_bytes()
    hits = [name.decode() for name in private if name in data]
    if hits:
        sys.exit(f"{path}: {', '.join(hits)}")
    links = subprocess.check_output(['otool', '-arch', 'all', '-L', path])
    if b'/PrivateFrameworks/' in links or b'.framework/' not in links:
        sys.exit(f"{path}: private or missing framework dependencies")
PY
