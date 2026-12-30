"""Validate the shared catalogs and emit native Apple bundle resources."""
import json
import re
import sys
from pathlib import Path


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Duplicate translation key")
    return result


def read(path):
    return json.loads(Path(path).read_text(encoding="utf-8"), object_pairs_hook=unique)


def check(language, base, strings):
    if base.keys() != strings.keys():
        raise ValueError(f"{language}: mismatched keys {base.keys() ^ strings.keys()}")
    for key, source in base.items():
        value = strings[key]
        params = r"\{\w*\}"
        if (not value.strip() or sorted(re.findall(params, value)) != sorted(re.findall(params, source))
                or re.findall(r"%\w+|%@", value) != re.findall(r"%\w+|%@", source)
                or value.count("\n") != source.count("\n")):
            raise ValueError(f"{language}: invalid translation for {key}")


def quote(value):
    return json.dumps(value, ensure_ascii=False)


def emit(path, mapping, strings):
    if len(set(mapping.values())) != len(mapping):
        raise ValueError(f"{path}: duplicate native key")
    lines = []
    for key, native in mapping.items():
        value = strings[key]
        # Single-argument messages shared with Rust use Apple's typed placeholders.
        if "{" in value:
            spec, = re.findall(r"%\w+|%@", native)
            value = re.sub(r"\{\w*\}", spec, value)
        lines.append(f"{quote(native)} = {quote(value)};\n")
    path.write_text("".join(lines), encoding="utf-8")


def main():
    platform, output = sys.argv[1:]
    if platform not in ("ios", "macos"):
        raise ValueError("Expected ios or macos")
    mapping = read("ios/localization.json")
    permissions = mapping["permissions"]
    if platform == "macos":
        permissions = {"record_voice_messages_to_send_in_chats": "NSMicrophoneUsageDescription",
                       "native_call_video_usage": "NSCameraUsageDescription"}
    base = read("locales/en.json")
    for path in sorted(Path("locales").glob("*.json")):
        strings = read(path)
        check(path.stem, base, strings)
        folder = Path(output) / (path.stem + ".lproj")
        folder.mkdir(parents=True, exist_ok=True)
        emit(folder / "InfoPlist.strings", permissions, strings)
        if platform == "ios":
            emit(folder / "Localizable.strings", mapping["strings"], strings)


if __name__ == "__main__":
    main()
