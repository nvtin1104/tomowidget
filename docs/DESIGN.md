# TomoWidget system design

This page describes how TomoWidget 0.1.0 works and what is not done yet. For an introduction, see the [README](../README.md).

- [Architecture](#architecture)
- [Widget contract](#widget-contract)
- [Widgets](#widgets)
- [Configuration](#configuration)
- [Languages](#languages)
- [Development](#development)
- [Status](#status)

## Architecture

TomoWidget is one Windows process with one manager window and one transparent window per visible widget. Only one copy runs at a time; opening it again shows the manager window of the running copy.

| Part | Source | Responsibility |
|---|---|---|
| App lifecycle | `src/app.rs` | Shared state, widget windows, background loop, dragging and placement |
| Manager | `src/manager.rs` | Widget list, customization pages, app settings |
| Widget framework | `src/widget/mod.rs` | `Widget` trait, settings schema, templates, registry |
| Widgets | `src/widget/{clock,music,usage}/` | Behavior and drawing of each widget |
| Configuration | `src/config.rs` | JSON storage and version upgrades |
| Windows calls | `src/platform/windows.rs` | Win32: monitors, window styles, blur, single instance. Uses physical pixels. |
| Shared UI | `src/theme.rs`, `src/menu.rs`, `src/tray.rs` | Colors, fonts, controls, right-click menu, tray icon |
| Sound | `src/sound.rs` | Built-in and uploaded alarm sounds |
| Languages | `src/i18n.rs`, `src/i18n/table.rs` | Translation lookup and strings |
| Logo | `src/logo.rs`, `build.rs` | One vector logo for the window, the tray and the `.exe` icon |

### Threads

The UI thread draws and must not wait for anything. Slow work runs elsewhere and leaves its latest result in shared memory:

- **Background loop:** every 200 ms it calls `tick` on the widgets that need it and plays alarm sounds. It checks for monitor changes every 2 seconds and saves changed configuration every second. `tick` must return quickly so alarms ring on time.
- **Data threads:** the media session, sound capture, lyrics, AI logs and AI command-line tools each have their own thread. They start on first use, are shared by all widgets of that kind, and stop reading a few seconds after the last widget stops asking.

### Rendering and windows

The app uses the `glow` renderer because `wgpu` draws an opaque background for transparent child windows on Windows. A widget returns the size it wants and the app resizes its window. Windows blurs a whole window, so blur turns off when an add-on needs clear space above the panel.

Positions are stored relative to a monitor. If that monitor is disconnected, the widget moves to the main screen temporarily. It returns when the monitor is back, unless you moved it in the meantime.

## Widget contract

Every widget implements the `Widget` trait:

- `manifest` and `settings` describe the widget as plain data. The app builds the customization page from them.
- `spawn` creates independent state for each copy.
- `tick` runs in the background, even when nothing is drawn.
- `ui` draws the widget and returns its size. It asks the app for help through actions such as `OpenSettings`.
- `load_state` and `save_state` convert the widget's own data to and from JSON.
- Optional methods add templates, previews, a custom background, or a setup requirement that keeps the widget off the desktop.

Stored values that are missing or invalid fall back to their defaults. A template replaces the whole appearance but keeps the settings about use, such as size, position lock, alarm sound and add-ons. Those keys are listed in `KEPT_BY_TEMPLATES`.

### Add a widget

1. Implement `Widget` in a new module under `src/widget/`.
2. Add it to `registry()` in `src/widget/mod.rs`.
3. Add its card and icon in `src/manager.rs`.
4. Add its text to `src/i18n/table.rs` in all six languages.

## Widgets

### Clock and alarms

The clock has three faces: minimal, with date, and analog. Alarms belong to the app rather than to one clock, so they ring even when all clocks are hidden or deleted.

- An alarm rings for up to 5 minutes and can be snoozed for 5 minutes.
- Stop and snooze appear inside visible clocks without changing their size. With no visible clock, the app does not open a window.
- Turning alarms off keeps the schedule. Alarms missed while they are off are not reported later.
- Uploaded sounds (MP3, WAV, OGG, FLAC or M4A, up to 50 MB) are copied to a `sounds` folder beside the configuration. If a file is missing, the default chime plays.

The time logic in `engine.rs` takes the current time as input and knows nothing about the UI, so it can be tested directly.

### Countdown and stopwatch

These are separate widgets that share their drawing code. A countdown runs for a duration or to a date and time. When it ends, it shows only its name; click the name to stop the sound and reset it.

Both have five templates: Default, Odometer, Dash LCD, Fill and Paper. They are declared in `src/widget/clock/settings.rs`.

Add-ons work with any template:

- **Cat ears** extend the panel outline and use its colors. Optional eyes follow the pointer.
- **Anime girl** sits while the timer is idle, walks while it runs, sleeps while it is paused, and calls you when time is up. She is drawn in code, without image files.

Clicks in the empty space around an add-on go to the window below.

### Music player

| Part | How it works |
|---|---|
| Playback | Reads and controls the Windows media session. It prefers a session that is playing, and estimates the position between updates because many apps report it rarely. |
| Sound wave | Captures the default output (WASAPI loopback) and splits it into bands with a 2,048-sample FFT. Capture stops while paused or hidden. |
| Lyrics | Looks up the song on LRCLIB one second after it settles and keeps results in memory only. |
| Cover | Reduced to a 256-pixel square. Its most vivid color can be used for the wave. |

- **Display:** everything, wave only, or lyrics only. Wave only never contacts LRCLIB.
- **Controls:** always shown or on hover. Wave only and lyrics only always use hover.
- **No lyrics:** the lyrics area is removed and the panel shrinks. In lyrics only, one line with the song title remains so the widget can still be found.
- **Motion:** the panel redraws about 60 times a second while the wave, cover or lyrics are moving. Small backward jumps in the reported position are ignored so lyrics do not flicker.
- **Templates:** Default, Compact (two lyric lines), Karaoke and Big wave.

### AI tokens

Each widget follows one tool for 7 or 30 days and refreshes about every 10 seconds. The total counts input, cache writes and output. Tokens read from cache are optional because they are usually many times larger.

| Tool | Source |
|---|---|
| Claude Code | `~/.claude/projects`, or `CLAUDE_CONFIG_DIR` |
| Codex | `~/.codex/sessions` and `archived_sessions`, or `CODEX_HOME` |
| Antigravity | `~/.gemini/antigravity*/conversations` |

Files are only read, and credentials are never opened. Usage on other computers or on the web is not included, and the 30-day total is too low if the tool has already deleted old logs. When a format changes, the widget reports that it cannot read the data rather than showing zero. Each source implements the `Reader` trait.

### AI limits

Shows the 5-hour and weekly limits as rings or bars, for one tool or several. The minimal style shows only the rings, side by side, with no text. Antigravity reports two model groups, so it has two pairs; the Claude and GPT pair can be hidden.

| Tool | Requires | Source |
|---|---|---|
| Claude Code | `claude`, signed in | `get_usage` request, every 5 minutes |
| Antigravity | `agy` 1.5.22 or later, signed in | `agy usage --json`, every 10 minutes |
| Codex | Used at least once | Log of the most recent Codex run |

The tools contact their own servers and send no messages, so this costs no tokens. The widget stays off the desktop until at least one tool is ready, and its customization page lists the remaining steps with commands to run.

## Configuration

Settings are stored in `%APPDATA%\TomoWidget\config\config.json`. Set `TOMOWIDGET_CONFIG_DIR` to use another folder for testing. The app still allows only one running copy.

The current format is version 7. Files from versions 2 to 6 are upgraded automatically, and the original is first saved beside it, for example as `config.v6.json`. A file that is damaged or older than version 2 is also saved, then replaced with defaults. Existing backups are never overwritten. A file from an unknown version is left alone and reported as an error.

## Languages

Vietnamese is both the default language and the lookup key for translations. Wrap new text in `t("…")` or `tf("… {}", value)`, then add a row to `src/i18n/table.rs`. A test fails if a string is missing from the table. Chinese, Korean and Japanese use fonts included with Windows.

## Development

```powershell
cargo run --release
```

```powershell
cargo test
```

```powershell
cargo clippy --all-targets -- -D warnings
```

Five tests are ignored by default because they use real data from this computer: `real_data`, `real_session`, `real_control`, `real_sound` and `real_lookup`. `real_control` changes what is playing, and `real_lookup` contacts LRCLIB. Run one by name:

```powershell
cargo test real_session -- --ignored --nocapture
```

## Status

All six widgets, shared alarms, templates, add-ons, multiple screens and six languages are working in 0.1.0.

### Not built yet

- [ ] **Widgets from outside the app.** The manifest and settings schema are already plain data so they can be loaded from a package, but there is no package format, loader or isolation yet.
- [ ] **Widget store.** Depends on external widgets.
- [ ] **Installer, code signing and automatic updates.** The app is a single unsigned `.exe`.
- [ ] **Automated builds and releases.** Tests and release builds are run by hand.

### Needed before a public release

- [ ] **Logo permission.** No permission has been requested from Anthropic, OpenAI or Google. See [the logo notes](../assets/logos/README.md), currently in Vietnamese.
- [ ] **Third-party notices.** The `.exe` must ship with the license texts of its libraries and fonts. This includes the audio decoder Symphonia, which is under MPL-2.0 and also requires saying where its source is available.
- [ ] **Terms for users.** The [license](../LICENSE) reserves all rights and does not yet say how people may use a downloaded copy.

### Not verified yet

- [ ] Music control with the Spotify desktop app.
- [ ] The sound wave after changing speakers during playback.
- [ ] Lyrics without timestamps in the running app.
- [ ] The latest lyric scrolling with a real song. It has been checked by automated tests, and an earlier build was recorded with sample lines.
- [ ] Hover controls with a real mouse. They are covered by automated tests.

### Known limitations

- Windows only.
- The sound wave reacts to every app, because it captures the whole output device.
- Antigravity's log format is undocumented and Claude Code's `get_usage` is experimental. Either can change without notice.
- Music redraws at about 60 frames a second and uses noticeable CPU while playing: 8% to 26% of one core in short tests with one widget.
