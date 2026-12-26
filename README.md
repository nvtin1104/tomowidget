# TomoWidget

**Desktop widgets for Windows: clocks, timers, a music player, and usage tracking for AI coding tools.**

Version 0.1.0 · Windows only · [System design](docs/DESIGN.md) · [License](LICENSE)

TomoWidget puts small glass panels on your desktop. Place as many as you like on any screen, style each one separately, and manage them all from one window. It is written in Rust with [egui](https://github.com/emilk/egui).

## What's included

| Widget | What it does |
|---|---|
| **Clock** | Minimal, with date, or analog. All clocks share one alarm schedule. |
| **Countdown** | Counts down a duration or to a date. Run several at once. |
| **Stopwatch** | Measures elapsed time. |
| **Music player** | Shows and controls what is playing in another app, with a live sound wave and lyrics. |
| **AI tokens** | Daily token chart for Claude Code, Codex or Antigravity. |
| **AI limits** | How much of your 5-hour and weekly limits you have used. |

### Highlights

- **Music that moves.** The sound wave follows the real audio and doubles as a seek bar. Lyrics scroll with the song; click a line to jump to it. Show everything, only the wave, or only the lyrics, let the cover spin, and color the wave from the cover.
- **Alarms that keep working.** Alarms ring even when every clock is hidden, as long as TomoWidget is running. Use a built-in sound or upload your own.
- **Your style.** Start from a template, then adjust fonts, colors, sizes, transparency and blur. Add a cat, dog, rabbit or bear frame to any clock or timer.
- **Several screens.** Drag a widget to any monitor. It returns to its place when you reconnect that monitor.
- **Six languages.** Tiếng Việt, English, Español, 简体中文, 한국어 and 日本語.

## Get started

1. Download the `.zip` file from the [latest release](https://github.com/nvtin1104/tomowidget/releases/latest) and extract it to a folder you will keep. There is no installer. TomoWidget needs 64-bit Windows.
2. Open `TomoWidget.exe`. The app is not code-signed, so Windows may show a SmartScreen warning the first time. It starts in Vietnamese; to switch, open **Cài đặt** (Settings) at the bottom left and choose a language.
3. Click **Add widget** and choose one.
4. Drag the widget where you want it. Click its gear to customize it.

Closing the manager window sends it to the system tray and your widgets keep running. To exit, right-click the tray icon and choose **Quit**. Turn on **Start with Windows** in **Settings** to open TomoWidget in the tray when you sign in.

To update, quit TomoWidget and replace the files in that folder. Your settings are kept.

### Build from source

Install [Rust](https://rustup.rs), then run:

```powershell
cargo build --release
```

The app is created at `target\release\tomowidget.exe`.

## Before you use it

- **Music** works with apps that report playback to Windows, such as Spotify or YouTube in a browser. Buttons the app does not support are dimmed. The wave follows all sound from your speakers, not only the music.
- **Lyrics** come from [LRCLIB](https://lrclib.net), and not every song has them. When there are none, the lyrics area hides itself.
- **AI limits** needs the official `claude` or `agy` command-line tool, signed in. Codex needs to have been used at least once. The widget lists any steps still to do.
- **AI tokens** counts only usage recorded on this computer.

## Privacy

TomoWidget has no account and no telemetry.

| Data | What happens to it |
|---|---|
| Settings and alarms | Stored on your computer in `%APPDATA%\TomoWidget\config` |
| Song title, artist, album and length | Sent to `lrclib.net` to find lyrics. Turn off **Show lyrics from lrclib.net** to stop this. For YouTube, this is the video title and channel name. |
| Speaker audio | Analyzed in memory to draw the wave, never saved or sent |
| AI tool logs | Read on your computer, never changed or sent |
| AI limits | Requested by the official Claude Code or Antigravity tool using its own sign-in. TomoWidget does not read your credentials. |

## Documentation

- [System design](docs/DESIGN.md): architecture, how each widget works, configuration, adding a widget, and what is not done yet.

## License

Copyright © 2026 nvtin1104. All rights reserved. You may use the official releases free of charge for personal, non-commercial purposes. The source code is available to view, but you may not copy, modify or distribute TomoWidget without written permission. See [LICENSE](LICENSE).

Third-party libraries and fonts keep their own licenses, which are included in each release. The Claude Code, Codex and Antigravity logos are trademarks of Anthropic, OpenAI and Google. TomoWidget is not affiliated with or endorsed by them.
