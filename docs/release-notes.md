The music player gets a new set of looks.

## What's new

- **Ten new music templates:** Big cover, Waves, Aurora, Halo, Vinyl, Cassette, Minimal, Lyrics, Neon and Night. The four earlier templates are still there.
- **Mix your own.** Six layouts, seven wave styles, three seek bars and four backgrounds, plus cover shape, font and accent color. Pick styles from pictures that use your widget's colors.
- **Sharper covers.** Browsers on Windows only provide very small covers. They are now smoothed instead of breaking into blocks. Fine detail missing from the original cannot be restored.
- **Shorter countdowns.** A countdown under an hour shows `30:00` instead of `00:30:00`. You can choose the full format in the widget's settings.
- **Slower spinning covers.** One turn now takes 20 seconds instead of 12.

Settings and alarms are kept, and existing music widgets keep their look. On Windows, quit TomoWidget from the tray icon, then replace the old files.

On Linux, the new styles have been tested on a virtual X11 screen, but not yet on GNOME, KDE or a real Wayland desktop.

## Install

**Windows (64-bit):** download the `.zip` file, extract it to a folder you will keep and open `TomoWidget.exe`. It is not code-signed, so Windows may show a SmartScreen warning the first time.

**Ubuntu 22.04, Debian 12 or later (64-bit x86):** download the `.deb` file, run `sudo apt install ./TomoWidget-*.deb` in that folder and open TomoWidget from the app menu.

**Other Linux systems with glibc 2.35 or later:** download the `.tar.gz` file, extract it to a folder you will keep and run `tomowidget`.

On Linux, TomoWidget runs on X11, and through XWayland on Wayland desktops. Background blur is not available there, and GNOME needs an extension such as AppIndicator to show the tray icon. You can compare a download with its `.sha256` file.

The app starts in Vietnamese. To switch, open **Cài đặt** (Settings) at the bottom left and choose a language.

## License

Free for personal, non-commercial use. You may not modify, redistribute or sell it. See `LICENSE.txt` in the download (`/usr/share/doc/tomowidget/copyright` for the `.deb`). The licenses of the included libraries and fonts are in `THIRD-PARTY-NOTICES.txt` and `RUST-STANDARD-LIBRARY.html`.

TomoWidget is not affiliated with or endorsed by Anthropic, OpenAI or Google. Their logos are their trademarks.
