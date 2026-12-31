"""Select the latest available iPhone 17 before compiling Rust."""
import json
import re
import subprocess
import sys


def select_device(devices):
    candidates = []
    for runtime, entries in devices.items():
        version = re.fullmatch(r"com\.apple\.CoreSimulator\.SimRuntime\.iOS-(\d+(?:-\d+)*)", runtime)
        if version:
            for device in entries:
                if device["name"] == "iPhone 17" and device["isAvailable"]:
                    candidates.append((tuple(map(int, version[1].split("-"))), device["udid"]))
    return max(candidates)[1] if candidates else None


if __name__ == "__main__":
    data = subprocess.check_output(["xcrun", "simctl", "list", "devices", "available", "-j"])
    udid = select_device(json.loads(data)["devices"])
    if not udid:
        subprocess.run(["xcrun", "simctl", "list", "runtimes"], stdout=sys.stderr, check=True)
        sys.exit("No available iPhone 17 simulator for the selected Xcode")
    print(udid)
