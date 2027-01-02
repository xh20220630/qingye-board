"""Plan a signed Android build, then verify its GitHub assets before updating the feed."""

import hashlib
import json
import os
import re
import sys
from pathlib import Path

APK = "QingyeCast.apk"
PREFIX = "cast-android-v"


def plan(previous, base, run):
    old = previous["tag_name"].removeprefix(PREFIX)
    if not re.fullmatch(r"\d+\.\d+\.\d+", base):
        raise ValueError("Invalid stable version")
    old_code = int(previous["assets"][0]["label"].split("-")[1])
    if run <= previous.get("run", old_code - 10000):
        return None
    if base == old:
        # Android permits same-code reinstalls. The public name orders previews within this tag.
        number = previous.get("preview", 0) + 1
        return base + "-preview." + str(number), old_code, number
    if tuple(map(int, base.split("."))) <= tuple(map(int, old.split("."))):
        raise ValueError("Refusing to publish an earlier version")
    code = 10000 + run
    if code <= old_code:
        raise ValueError("Stable versionCode must increase")
    return base, code, 0


def manifest(previous, base, run, remote, apk, changes):
    version, code, number = plan(previous, base, run)
    tag = PREFIX + base
    if remote["tagName"] != tag or not 0 < len(apk) <= 48 * 1024 * 1024:
        raise ValueError("Unexpected tag or APK size")
    digest = hashlib.sha256(apk).hexdigest()
    label = f"android-{code}-{digest}"
    files = {item["name"]: item for item in remote["assets"]}
    alias = f"QingyeCast-{version}.apk"
    name = alias if number else APK
    for key in {name, alias}:
        if files[key]["digest"] != "sha256:" + digest or files[key]["size"] != len(apk):
            raise ValueError(f"Uploaded file does not match the verified APK: {key}")
    if files[name]["label"] != label:
        raise ValueError("Incorrect release metadata")
    asset = dict(name=name, label=label, size=len(apk))
    if number:
        stable = previous["assets"][0]
        if (stable["name"] != APK or files[APK]["label"] != stable["label"]
                or files[APK]["size"] != stable["size"]
                or files[APK]["digest"] != "sha256:" + stable["label"].split("-")[2]):
            raise ValueError("Stable APK changed while publishing preview")
        return {**previous, "run": run, "preview": number, "assets": [stable, dict(asset, changes=changes)]}
    return dict(tag_name=tag, run=run, assets=[asset], changes=changes)


def main():
    feed = Path(os.environ["RUNNER_TEMP"]) / "cast-updates" / "latest.json"
    previous, = json.loads(feed.read_text(encoding="utf-8"))
    base = Path("stable-version.txt").read_text(encoding="utf-8").strip()
    run = int(os.environ["GITHUB_RUN_NUMBER"])
    if sys.argv[1] == "plan":
        build = plan(previous, base, run)
        with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as env:
            if build is None:
                print("Already published or superseded")
                print("SKIP=true", file=env)
                return
            version, code, number = build
            print(f"Building {version} ({code})")
            print(f"VERSION={version}\nCODE={code}\nTAG={PREFIX}{base}\nPREVIEW={number}", file=env)
        return
    if sys.argv[1] != "verify":
        raise ValueError("Expected plan or verify")
    remote = json.loads((Path(os.environ["RUNNER_TEMP"]) / "release.json").read_text(encoding="utf-8"))
    notes = Path("release-notes.txt").read_text(encoding="utf-8").splitlines()
    record = manifest(previous, base, run, remote, Path(APK).read_bytes(), [s for s in notes if s])
    feed.write_text(json.dumps([record], ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
