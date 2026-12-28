"""Build a portable, offline review file with no external assets."""

import argparse
import base64
import json
import re
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("preview", choices=["index", "accounts"], nargs="?", default="index")
name = parser.parse_args().preview
root = Path(__file__).resolve().parent
output = root.parent / "target" / ("Federra-Accounts.html" if name == "accounts" else "Federra-Preview.html")
output.parent.mkdir(exist_ok=True)
html = (root / f"{name}.html").read_text()
style = "style.css" if name == "index" else "accounts.css"
css = (root / style).read_text()
html = html.replace(f'<link rel="stylesheet" href="{style}">', f"<style>{css}</style>")
if name == "accounts":
    icon = "../ios/Resources/Assets.xcassets/AppIcon.appiconset/AppIcon.png"
    html = html.replace(icon, "data:image/png;base64," + base64.b64encode((root / icon).read_bytes()).decode())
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
