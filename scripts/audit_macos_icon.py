"""Check Launch Services for old Federra notification icons. Read-only by default."""
import argparse
import hashlib
import json
import plistlib
import subprocess
from pathlib import Path

INSTALLED = Path("/Applications/Federra.app")
REGISTER = ("/System/Library/Frameworks/CoreServices.framework/Frameworks/"
            "LaunchServices.framework/Support/lsregister")
LEGACY = "8355eeeaada5903210ed739576c69c88d0566fa2b1c6625aab137baed31ebeee"
BUNDLE_ID = "org.example.ElementNative"


def registrations():
    script = """
    ObjC.import("AppKit")
    const id = "%s", w = $.NSWorkspace.sharedWorkspace
    const urls = w.URLsForApplicationsWithBundleIdentifier(id)
    const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier(id)
    const paths = [], running = []
    for (let i=0; i<urls.count; i++) paths.push(ObjC.unwrap(urls.objectAtIndex(i).path))
    for (let i=0; i<apps.count; i++) running.push(ObjC.unwrap(apps.objectAtIndex(i).bundleURL.path))
    JSON.stringify([paths, running])
    """ % BUNDLE_ID
    result = subprocess.check_output(
        ["/usr/bin/osascript", "-l", "JavaScript", "-"], input=script, text=True)
    paths, running = json.loads(result)
    return set(map(Path, paths)), {Path(path).resolve() for path in running}


def artwork(app):
    try:
        contents = app / "Contents"
        plist = contents / "Info.plist"
        if not app.is_absolute() or plist.resolve() != plist:
            return None
        info = plistlib.loads(plist.read_bytes())
        if not isinstance(info, dict):
            return None
        name = info.get("CFBundleIconFile")
        if info.get("CFBundleIdentifier") != BUNDLE_ID or not name or Path(name).name != name:
            return None
        icon = contents / "Resources" / name
        if icon.resolve() == icon and icon.is_file():
            return hashlib.sha256(icon.read_bytes()).hexdigest()
    except (OSError, ValueError, TypeError, plistlib.InvalidFileException):
        pass
    return None


def audit(root):
    if root is not None:
        root = root.resolve(strict=True)
        if not root.is_dir() or root == root.parent:
            raise SystemExit("Provide a backup directory.")
    paths, running = registrations()
    current = artwork(INSTALLED)
    legacy = []
    for app in sorted(paths):
        # Launch Services can retain an older directory alias. Keep its original
        # registration path but require both names to be within the selected root.
        actual = app.parent.resolve() / app.name
        digest = artwork(actual)
        label = "installed artwork" if digest and digest == current else "unknown"
        if digest == LEGACY:
            label = "legacy"
        print(label, app, "(running)" if actual in running else "")
        if (digest == LEGACY and actual not in running and root is not None
                and root in app.parents and root in actual.parents):
            legacy.append(app)
    if root is None:
        return
    if not current or current == LEGACY or INSTALLED not in paths:
        raise SystemExit("Install the current Federra app first.")
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict",
                    f'-R=anchor apple generic and identifier "{BUNDLE_ID}"', INSTALLED], check=True)
    for app in legacy:
        subprocess.run([REGISTER, "-u", app], check=True)
    subprocess.run([REGISTER, "-f", INSTALLED], check=True)
    updated, _ = registrations()
    if INSTALLED not in updated or updated.intersection(legacy):
        raise SystemExit("Launch Services did not update all requested registrations.")
    print(f"Refreshed Federra. Unregistered {len(legacy)} old copies. No files deleted.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--repair-under", type=Path, metavar="BACKUP_DIR",
                        help="Unregister inactive legacy copies under this directory and refresh Federra")
    audit(parser.parse_args().repair_under)
