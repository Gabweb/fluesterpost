#!/usr/bin/env python3
"""Copies the license files of all packages in the core into one folder: licenses.py TARGET_FOLDER"""
import json, pathlib, shutil, subprocess, sys

root = pathlib.Path(__file__).resolve().parent.parent
target = pathlib.Path(sys.argv[1])
command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-unknown-linux-gnu"]
data = json.loads(subprocess.check_output(command, cwd=root / "core"))
for package in data["packages"]:
    if package["name"] == "fluesterpost-core":
        continue
    folder = pathlib.Path(package["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))]
    if not files:
        sys.exit(f"{package['name']}: no license file")
    into = target / f"{package['name']}-{package['version']}"
    into.mkdir(parents=True)
    for file in files:
        shutil.copyfile(file, into / file.name)
if not list(target.glob("quill-*/NOTICE")):
    sys.exit("the NOTICE of Quill is missing")
