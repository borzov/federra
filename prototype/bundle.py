"""Build a portable, offline review file with no external assets."""

import base64
import json
import re
from pathlib import Path

root = Path(__file__).resolve().parent
output = root.parent / "target" / "Federra-Preview.html"
output.parent.mkdir(exist_ok=True)
html = (root / "index.html").read_text()
css = (root / "style.css").read_text()
html = html.replace('<link rel="stylesheet" href="style.css">', f"<style>{css}</style>")
images = {
    p.stem: "data:image/jpeg;base64," + base64.b64encode(p.read_bytes()).decode()
    for p in sorted((root / "img").glob("*.jpg"))
}
license_text = (root / "LUCIDE-LICENSE").read_text()
html = html.replace(
    "<body>",
    f"<body>\n<!--\n{license_text}\nPhotos: Unsplash and Random User\n-->\n"
    f"<script>window.embeddedImages={json.dumps(images)}</script>",
)
html = re.sub(
    '<script src="(.*?)"></script>',
    lambda m: "<script>\n" + (root / m[1]).read_text() + "\n</script>",
    html,
)
output.write_text(html)
