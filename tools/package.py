"""Đóng gói bản phát hành: chương trình, LICENSE và giấy phép của mọi thư viện đi kèm.

Chạy sau `cargo build --release --locked`, trên đúng hệ điều hành của bản đó: Windows ra .zip,
Linux ra .tar.gz và .deb. Kết quả nằm trong dist của thư mục target.
"""

import hashlib
import json
import re
import shutil
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LINUX = sys.platform == "linux"
TARGET = "x86_64-unknown-linux-gnu" if LINUX else "x86_64-pc-windows-msvc"
LICENSE_FILE = re.compile(r"(licen[sc]e|unlicense|copying|copyright|notice|ofl|ufl)", re.I)

# Một số crate không kèm văn bản giấy phép. Lấy văn bản chuẩn từ crate khác dùng cùng giấy phép.
STANDARD_TEXTS = {
    "Apache-2.0": ("winit", "LICENSE"),
    "MPL-2.0": ("option-ext", "LICENSE.txt"),
    "BSL-1.0": ("error-code", "LICENSE"),
}

# Crate chỉ để giấy phép ở lời chú thích đầu mã nguồn.
IN_SOURCE = {"qrcodegen": "src/lib.rs"}

# Ngoài libasound2, các thư viện X11 và OpenGL được mở lúc chạy nên dpkg-shlibdeps không thấy.
# tzdata: múi giờ cho đồng hồ và báo thức.
CONTROL = """Package: tomowidget
Version: {version}
Architecture: amd64
Maintainer: {author} <{author}@users.noreply.github.com>
Installed-Size: {size}
Depends: libc6 (>= 2.35), libgcc-s1, libasound2t64 | libasound2, libegl1, libgl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, tzdata, fonts-dejavu-core | fonts-noto-core
Recommends: fonts-noto-cjk, fonts-noto-core
Section: utils
Priority: optional
Homepage: {repository}
Description: Desktop clocks, music and AI usage widgets
 Clocks, countdowns, stopwatches, a music player with lyrics, and usage
 tracking for Claude Code, Codex and Antigravity. Runs on X11, and through
 XWayland on Wayland desktops.
"""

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
    """Các crate được liên kết vào chương trình, bỏ phần chỉ dùng khi build hoặc test."""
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
    # Metadata gộp tính năng của mọi hệ điều hành nên còn thừa; cargo tree chỉ kê thứ thật sự được build.
    tree = run("cargo", "tree", "--locked", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}")
    built = {tuple(line.split()[:2]) for line in tree.splitlines()}
    shipped = [p for p in (packages[i] for i in seen) if (p["name"], f"v{p['version']}") in built]
    return sorted(shipped, key=lambda p: (p["name"], p["version"]))


def read(path):
    text = path.read_bytes().decode("utf-8-sig", errors="replace")
    return "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")


def license_texts(package, standard):
    folder = Path(package["manifest_path"]).parent
    files = [f for f in sorted(folder.iterdir()) if f.is_file() and LICENSE_FILE.match(f.name)]
    texts = [read(f) for f in files]
    if source := IN_SOURCE.get(package["name"]):
        comment = read(folder / source).removeprefix("/*").split("*/")[0]
        texts.append("\n".join(line.strip().removeprefix("*").strip() for line in comment.splitlines()).strip())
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
    standard = {n: read(folders[c] / f) for n, (c, f) in STANDARD_TEXTS.items() if c in folders}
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


def checksum(archive):
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    Path(f"{archive}.sha256").write_text(f"{digest}  {archive.name}\n", newline="\n")
    print(archive, digest)


def pack_zip(folder):
    archive = folder.parent / f"{folder.name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for file in sorted(folder.iterdir()):
            z.write(file, f"{folder.name}/{file.name}")
    checksum(archive)


def pack_tar(folder):
    def owner(info):
        info.uid = info.gid = 0
        info.uname = info.gname = "root"
        info.mode = 0o755 if info.isdir() or info.name.endswith("/tomowidget") else 0o644
        return info

    archive = folder.parent / f"{folder.name}.tar.gz"
    with tarfile.open(archive, "w:gz") as t:
        t.add(folder, folder.name, filter=owner)
    checksum(archive)


def pack_deb(folder, root, icons):
    tree = folder.parent / "deb"
    if tree.exists():
        shutil.rmtree(tree)

    def put(source, target, mode=0o644):
        target = tree / target
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        target.chmod(mode)

    put(folder / "tomowidget", "usr/bin/tomowidget", 0o755)
    put(ROOT / "tools/linux/tomowidget.desktop", "usr/share/applications/tomowidget.desktop")
    for icon in icons.glob("*.png"):
        put(icon, f"usr/share/icons/hicolor/{icon.stem}x{icon.stem}/apps/tomowidget.png")
    # Debian quy định tên "copyright" cho giấy phép của chính gói.
    put(folder / "LICENSE.txt", "usr/share/doc/tomowidget/copyright")
    for name in ("THIRD-PARTY-NOTICES.txt", "RUST-STANDARD-LIBRARY.html"):
        put(folder / name, f"usr/share/doc/tomowidget/{name}")

    size = sum(f.stat().st_size for f in tree.rglob("*") if f.is_file()) // 1024
    control = tree / "DEBIAN/control"
    control.parent.mkdir()
    control.write_text(
        CONTROL.format(
            version=root["version"],
            author=root["authors"][0],
            size=size,
            repository=root["repository"],
        ),
        encoding="utf-8",
    )
    for path in [tree, *tree.rglob("*")]:
        if path.is_dir():
            path.chmod(0o755)
    archive = folder.parent / f"{folder.name}.deb"
    run("dpkg-deb", "--root-owner-group", "-Zxz", "--build", str(tree), str(archive))
    checksum(archive)


def main():
    meta = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET))
    root = next(p for p in meta["packages"] if p["id"] == meta["resolve"]["root"])
    target = Path(meta["target_directory"])
    dist = target / "dist"
    folder = dist / f"TomoWidget-{root['version']}-{'linux' if LINUX else 'windows'}-x64"
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True)

    built, shipped, newline = ("tomowidget", "tomowidget", "\n") if LINUX else ("tomowidget.exe", "TomoWidget.exe", "\r\n")
    shutil.copy2(target / "release" / built, folder / shipped)
    (folder / "LICENSE.txt").write_text(read(ROOT / "LICENSE") + "\n", encoding="utf-8", newline=newline)
    (folder / "THIRD-PARTY-NOTICES.txt").write_text(notices(meta), encoding="utf-8", newline=newline)
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    shutil.copy2(sysroot / "share/doc/rust/COPYRIGHT-library.html", folder / "RUST-STANDARD-LIBRARY.html")

    if LINUX:
        icons = target / "icons"
        run("cargo", "run", "--release", "--locked", "--example", "icon", "--", str(icons))
        pack_tar(folder)
        pack_deb(folder, root, icons)
    else:
        pack_zip(folder)


if __name__ == "__main__":
    main()
