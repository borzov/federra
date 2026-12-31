"""Scope ordinary PRs using the actual merge tree, including deleted paths."""
import json
import os
import subprocess


def scope(paths):
    if not paths:
        return "all"
    if all(p in {"README.md", "CONTRIBUTING.md", "CHANGELOG.md"}
           or (p.startswith("docs/") and p.endswith(".md")) for p in paths):
        return "docs"
    desktop = {"scripts/package-windows.ps1", "scripts/windows_cache.py", "scripts/package-macos.sh",
               "packaging/ElementNative.nsi", "packaging/ElementNative.ico", "packaging/windows-auth.rs"}
    if all(p in desktop or p.startswith("packaging/macos-menu/") for p in paths):
        return "desktop"
    return "all"


def pr_scope(pr):
    if pr["head"]["ref"].startswith("release/"):
        return "all"
    if pr["draft"]:
        return "draft"
    try:
        parents = subprocess.check_output(["git", "show", "-s", "--format=%P", "HEAD"], text=True)
        if parents.split() != [pr["base"]["sha"], pr["head"]["sha"]]:
            return "all"
        diff = subprocess.check_output(["git", "diff", "--name-only", "-z", "--no-renames", "HEAD^1", "HEAD"])
    except subprocess.CalledProcessError:
        return "all"
    return scope(os.fsdecode(diff).split("\0")[:-1])


if __name__ == "__main__":
    with open(os.environ["GITHUB_EVENT_PATH"]) as event:
        print(pr_scope(json.load(event)["pull_request"]))
