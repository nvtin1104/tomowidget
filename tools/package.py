"""Đóng gói bản phát hành: .exe, LICENSE và giấy phép của mọi thư viện đi kèm.

Chạy sau `cargo build --release --locked`. Kết quả nằm trong target/dist.
"""

import hashlib
import json
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
LICENSE_FILE = re.compile(r"(licen[sc]e|unlicense|copying|copyright|notice|ofl|ufl)", re.I)

# Một số crate không kèm văn bản giấy phép. Lấy văn bản chuẩn từ crate khác dùng cùng giấy phép.
STANDARD_TEXTS = {
    "Apache-2.0": ("winit", "LICENSE"),
    "MPL-2.0": ("option-ext", "LICENSE.txt"),
    "BSL-1.0": ("error-code", "LICENSE"),
}

# AccessKit có phần lấy từ Chromium nhưng gói trên crates.io thiếu tệp LICENSE.chromium.
CHROMIUM = """Copyright 2018, 2021 The Chromium Authors. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google Inc. nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def run(*args):
    return subprocess.run(args, cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout


def shipped_packages(meta):
    """Các crate được liên kết vào .exe, bỏ phần chỉ dùng khi build hoặc test."""
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = meta["resolve"]["root"]
    seen, stack = set(), [root]
    while stack:
        current = stack.pop()
        if current in seen:
            continue
        seen.add(current)
        for dep in nodes[current]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                stack.append(dep["pkg"])
    seen.remove(root)
    return sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"]))


def read(path):
    text = path.read_bytes().decode("utf-8-sig", errors="replace")
    return "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")


def license_texts(package, standard):
    folder = Path(package["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and LICENSE_FILE.match(f.name)]
    texts = [read(f) for f in files]
    if not texts:
        name = next((n for n in standard if n in (package["license"] or "")), None)
        if name is None:
            sys.exit(f"{package['name']}: không có văn bản giấy phép ({package['license']})")
        texts.append(standard[name])
    if package["name"] == "epaint_default_fonts":
        texts += [f"{f.name}\n\n{read(f)}" for f in sorted((folder / "fonts").glob("*.txt"))]
    if package["name"].startswith("accesskit"):
        texts.append(CHROMIUM)
    return texts


def notices(meta):
    packages = shipped_packages(meta)
    folders = {p["name"]: Path(p["manifest_path"]).parent for p in meta["packages"]}
    standard = {n: read(folders[c] / f) for n, (c, f) in STANDARD_TEXTS.items()}
    # Gộp các văn bản giống hệt nhau, chỉ khác cách xuống dòng.
    groups = {}
    for package in packages:
        for text in license_texts(package, standard):
            groups.setdefault(" ".join(text.split()), (text, []))[1].append(package)

    line = "=" * 80
    out = [
        "THIRD-PARTY NOTICES FOR TOMOWIDGET",
        "",
        "TomoWidget includes the libraries and fonts below. Each stays under its own",
        "license. The full texts follow the list.",
        "",
        "Source code: every library is available, unmodified, at",
        "https://crates.io/crates/<name>/<version>. This includes the libraries under the",
        "Mozilla Public License 2.0 (Symphonia and option-ext).",
        "",
        "SQLite, included through libsqlite3-sys, is in the public domain.",
        "Notices for the Rust standard library are in RUST-STANDARD-LIBRARY.html.",
        "",
        line,
        "",
    ]
    out += [f"{p['name']} {p['version']}  -  {p['license'] or 'see text'}" for p in packages]
    for text, users in groups.values():
        out += ["", line, "Applies to:"]
        out += [f"  {p['name']} {p['version']}" for p in users]
        out += [line, "", text]
    return "\n".join(out) + "\n"


def main():
    meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET))
    root = next(p for p in meta["packages"] if p["id"] == meta["resolve"]["root"])
    name = f"TomoWidget-{root['version']}-windows-x64"
    dist = Path(meta["target_directory"]) / "dist"
    folder = dist / name
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True)

    shutil.copy2(Path(meta["target_directory"]) / "release" / "tomowidget.exe", folder / "TomoWidget.exe")
    (folder / "LICENSE.txt").write_text(read(ROOT / "LICENSE") + "\n", encoding="utf-8", newline="\r\n")
    (folder / "THIRD-PARTY-NOTICES.txt").write_text(notices(meta), encoding="utf-8", newline="\r\n")
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    shutil.copy2(sysroot / "share/doc/rust/COPYRIGHT-library.html", folder / "RUST-STANDARD-LIBRARY.html")

    archive = dist / f"{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for file in sorted(folder.iterdir()):
            z.write(file, f"{name}/{file.name}")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    (dist / f"{archive.name}.sha256").write_text(f"{digest}  {archive.name}\n", newline="\n")
    print(archive, digest)


if __name__ == "__main__":
    main()
