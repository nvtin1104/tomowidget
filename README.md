# TomoWidget

**Desktop widgets for Windows and Linux: clocks, timers, a music player, file sharing with phones and other computers, and usage tracking for AI coding tools.**

Version 0.3.0 · Windows and Linux · [System design](docs/DESIGN.md) · [License](LICENSE)

TomoWidget puts small glass panels on your desktop. Place as many as you like on any screen, style each one separately, and manage them all from one window. It is written in Rust with [egui](https://github.com/emilk/egui).

## What's included

| Widget | What it does |
|---|---|
| **Clock** | Minimal, with date, or analog. All clocks share one alarm schedule. |
| **Countdown** | Counts down a duration or to a date. Run several at once. |
| **Stopwatch** | Measures elapsed time. |
| **Music player** | Shows and controls what is playing in another app, with a live sound wave and lyrics, in 16 ready-made looks. |
| **File sharing** | Sends files to your phone or another computer and receives files from them. Works over the same Wi-Fi, over the Internet through Cloudflare, or over Wi-Fi made by your computer. The phone needs no app; the other computer needs TomoWidget. |
| **AI tokens** | Daily token chart for Claude Code, Codex or Antigravity. |
| **AI limits** | How much of your 5-hour and weekly limits you have used. |

### Highlights

- **Music that moves.** The sound wave follows the real audio and doubles as a seek bar. Lyrics scroll with the song; click a line to jump to it. Show everything, only the wave, or only the lyrics. Big covers, records and background lights pulse with the beat, and a new song fades in. Pick from 16 templates, including a big cover, a spinning record, a cassette and lyrics beside the cover, or mix your own from nine wave styles, three seek bars and four backgrounds.
- **Files without a cable.** Scan a QR code with the phone's camera, then drop files on the phone in the widget to send them. Files from the phone land in the widget, and you drag them out to any folder or app.
- **Alarms that keep working.** Alarms ring even when every clock is hidden, as long as TomoWidget is running. Use a built-in sound or upload your own.
- **Color themes.** Pick from six themes, five dark and one light, on first launch or later in Settings. The app and your widgets change together, and colors you chose yourself stay.
- **Your style.** Start from a template, then adjust fonts, colors, sizes, transparency and blur. Add a cat, dog, rabbit or bear frame to any clock or timer.
- **Several screens.** Drag a widget to any monitor. It returns to its place when you reconnect that monitor.
- **Six languages.** Tiếng Việt, English, Español, 简体中文, 한국어 and 日本語.

## Get started

1. Download the file for your system from the [latest release](https://github.com/nvtin1104/tomowidget/releases/latest), then install and open it as described below.
2. The first time it opens, choose your language and a color theme, then click the button at the bottom. The page starts in Vietnamese. You can change both later in **Settings** at the bottom left.
3. Click **Add widget** and choose one.
4. Drag the widget where you want it. Click its gear to customize it.

### Windows

TomoWidget needs 64-bit Windows. There is no installer: extract the `.zip` file to a folder you will keep and open `TomoWidget.exe`. The app is not code-signed, so Windows may show a SmartScreen warning the first time.

### Linux

TomoWidget needs a 64-bit x86 computer with glibc 2.35 or later, such as Ubuntu 22.04 or Debian 12. It runs on X11, and through XWayland on Wayland desktops.

On Ubuntu, Debian and related systems, install the `.deb` file, then open TomoWidget from the app menu:

```bash
sudo apt install ./TomoWidget-0.3.0-linux-x64.deb
```

On other systems, extract the `.tar.gz` file to a folder you will keep and run `tomowidget`. It uses ALSA, OpenGL and X11 libraries that most desktops already have. Install Noto Sans if text shows as boxes, and Noto Sans CJK for Chinese, Korean and Japanese.

Some things differ from Windows:

- Background blur is not available. Transparency needs a desktop with compositing, which most have.
- GNOME shows tray icons only with an extension such as [AppIndicator](https://extensions.gnome.org/extension/615/appindicator-support/). Without a tray, closing the manager window minimizes it.
- On Wayland, a right-click menu closes when the pointer moves away, because TomoWidget cannot see clicks in other apps.

### Everyday use

Closing the manager window sends it to the system tray and your widgets keep running. To exit, right-click the tray icon and choose **Quit**. Turn on **Start with Windows** (**Start at login** on Linux) in **Settings** to open TomoWidget in the tray when you sign in.

To update, quit TomoWidget, then replace the files in that folder or install the new `.deb` file. Your settings are kept.

### Build from source

Install [Rust](https://rustup.rs), then run:

```powershell
cargo build --release
```

The app is created at `target\release\tomowidget.exe`, or `target/release/tomowidget` on Linux. On Linux, first install a C compiler, `pkg-config` and the ALSA headers (`build-essential pkg-config libasound2-dev` on Ubuntu).

## Before you use it

- **Music** works with apps that report playback to the system, such as Spotify or YouTube in a browser. On Linux, this means apps that support MPRIS. Buttons the app does not support are dimmed. The wave follows all sound from your speakers, not only the music.
- **Lyrics** come from [LRCLIB](https://lrclib.net), and not every song has them. When there are none, the lyrics area hides itself.
- **File sharing** is simplest with both devices on the same network. Some guest networks keep devices apart; the QR card has two other ways for that. **Internet** needs Cloudflare's free `cloudflared` tool, which the widget helps you install, and does not always work, because Cloudflare offers it for testing. **Hotspot** needs a Wi-Fi card that can broadcast. On Windows, press **Allow** on the widget's page once to let other devices through the firewall. Between two computers the connection is encrypted. To a phone on the same network it is not, so use that on networks you trust.
- **AI limits** needs the official `claude` or `agy` command-line tool, signed in. Codex needs to have been used at least once. The widget lists any steps still to do.
- **AI tokens** counts only usage recorded on this computer.

## Privacy

TomoWidget has no account and no telemetry.

| Data | What happens to it |
|---|---|
| Settings and alarms | Stored on your computer in `%APPDATA%\TomoWidget\config`, or `~/.config/tomowidget` on Linux |
| Song title, artist, album and length | Sent to `lrclib.net` to find lyrics. Turn off **Show lyrics from lrclib.net** to stop this. For YouTube, this is the video title and channel name. |
| Cover art | On Linux, downloaded from the address the music app gives when it is not a file on your computer. On Windows, the music app provides the picture itself. |
| Speaker audio | Analyzed in memory to draw the wave and find the beat, never saved or sent. With the wave turned off, a big cover, record, cassette or glowing background still listens while music plays; turn off **Pulse with the beat** to stop this. |
| Shared files | Sent straight between your computer and the linked device over your network. The exception is a tunnel that you open yourself: then files pass through Cloudflare's servers, which decrypt and can read them. To open one, the app also asks `cloudflare-dns.com` and Cloudflare's name servers about the new address. The port is open only while sharing is on and the widget is showing. During that time, other computers on the network can see this computer's name; you can turn that off. Received files go to `Downloads/TomoWidget` unless you choose another folder. |
| AI tool logs | Read on your computer, never changed or sent |
| AI limits | Requested by the official Claude Code or Antigravity tool using its own sign-in. TomoWidget does not read your credentials. |

## Documentation

- [System design](docs/DESIGN.md): architecture, how each widget works, configuration, adding a widget, and what is not done yet.
- [File sharing](docs/SHARING.md): how other devices connect, the calls they use, and the safety rules.

## License

Copyright © 2026 nvtin1104. All rights reserved. You may use the official releases free of charge for personal, non-commercial purposes. The source code is available to view, but you may not copy, modify or distribute TomoWidget without written permission. See [LICENSE](LICENSE).

Third-party libraries and fonts keep their own licenses, which are included in each release. The Claude Code, Codex and Antigravity logos are trademarks of Anthropic, OpenAI and Google. TomoWidget is not affiliated with or endorsed by them.
