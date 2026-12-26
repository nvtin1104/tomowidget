First public release of TomoWidget: desktop clocks, countdowns, stopwatches, a music player with lyrics, and usage tracking for Claude Code, Codex and Antigravity.

## Install

**Windows (64-bit):** download the `.zip` file, extract it to a folder you will keep and open `TomoWidget.exe`. It is not code-signed, so Windows may show a SmartScreen warning the first time.

**Ubuntu 22.04, Debian 12 or later (64-bit x86):** download the `.deb` file, run `sudo apt install ./TomoWidget-*.deb` in that folder and open TomoWidget from the app menu.

**Other Linux systems with glibc 2.35 or later:** download the `.tar.gz` file, extract it to a folder you will keep and run `tomowidget`.

On Linux, TomoWidget runs on X11, and through XWayland on Wayland desktops. Background blur is not available there. You can compare a download with its `.sha256` file.

The app starts in Vietnamese. To switch, open **Cài đặt** (Settings) at the bottom left and choose a language.

## License

Free for personal, non-commercial use. You may not modify, redistribute or sell it. See `LICENSE.txt` in the download (`/usr/share/doc/tomowidget/copyright` for the `.deb`). The licenses of the included libraries and fonts are in `THIRD-PARTY-NOTICES.txt` and `RUST-STANDARD-LIBRARY.html`.

TomoWidget is not affiliated with or endorsed by Anthropic, OpenAI or Google. Their logos are their trademarks.
