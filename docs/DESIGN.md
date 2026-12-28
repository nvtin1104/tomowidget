# TomoWidget system design

This page describes how TomoWidget 0.3.0 works and what is not done yet. For an introduction, see the [README](../README.md).

- [Architecture](#architecture)
- [Widget contract](#widget-contract)
- [Widgets](#widgets)
- [Color themes](#color-themes)
- [Configuration](#configuration)
- [Languages](#languages)
- [Development](#development)
- [Status](#status)

## Architecture

TomoWidget is one process with one manager window and one transparent window per visible widget. Only one copy runs at a time; opening it again shows the manager window of the running copy.

| Part | Source | Responsibility |
|---|---|---|
| App lifecycle | `src/app.rs` | Shared state, widget windows, background loop, dragging and placement |
| Manager | `src/manager.rs` | Widget list, customization pages, app settings |
| Widget framework | `src/widget/mod.rs` | `Widget` trait, settings schema, templates, registry |
| Widgets | `src/widget/{clock,music,share,usage}/` | Behavior and drawing of each widget |
| Configuration | `src/config.rs` | JSON storage and version upgrades |
| System calls | `src/platform/{windows,linux}.rs` | Monitors, window styles, blur, fonts, dragging files out, single instance: Win32 or X11. Uses physical pixels. `src/platform/mod.rs` holds the shared part. |
| Shared UI | `src/theme.rs`, `src/theme/palette.rs`, `src/menu.rs`, `src/tray.rs` | Color themes, fonts, controls, right-click menu, tray icon |
| Sound | `src/sound.rs` | Built-in and uploaded alarm sounds |
| Languages | `src/i18n.rs`, `src/i18n/table.rs` | Translation lookup and strings |
| Logo | `src/logo.rs`, `build.rs` | One vector logo for the window, the tray, the `.exe` icon and the Linux icon files (`examples/icon.rs`) |

### Threads

The UI thread draws and must not wait for anything. Slow work runs elsewhere and leaves its latest result in shared memory:

- **Background loop:** every 200 ms it calls `tick` on the widgets that need it and plays alarm sounds. It checks for monitor changes every 2 seconds and saves changed configuration every second. `tick` must return quickly so alarms ring on time.
- **Data threads:** the media session, sound capture, lyrics, AI logs and AI command-line tools each have their own thread. They start on first use, are shared by all widgets of that kind, and stop reading a few seconds after the last widget stops asking.
- **Sharing threads:** one thread opens and closes the port and cleans up. The server uses one thread per connection.

### Rendering and windows

The app uses the `glow` renderer because `wgpu` draws an opaque background for transparent child windows on Windows. A widget returns the size it wants and the app resizes its window. Windows blurs a whole window, so blur turns off when an add-on needs clear space above the panel.

Positions are stored relative to a monitor. If that monitor is disconnected, the widget moves to the main screen temporarily. It returns when the monitor is back, unless you moved it in the meantime.

### Linux

The app always uses X11, through XWayland on Wayland desktops, because native Wayland does not let an app place its own windows. `src/platform/linux.rs` provides the same functions as `windows.rs`:

| Need | How it works |
|---|---|
| Monitors | RandR. A monitor is identified by its port, such as `DP-1`. |
| No focus stealing | Widgets clear the input hint, and set it while an alarm is being edited. They are first created hidden, then shown once this is set. |
| Click-through | An empty input region through the Shape extension |
| Closing a menu | Raw XInput2 events for clicks outside and Esc. XWayland does not report clicks in other apps, so there the menu also closes 1.5 seconds after the pointer leaves it. |
| Dragging files out | The XDND protocol on a separate X connection and thread, so widgets keep moving |
| Tray | StatusNotifierItem over D-Bus. Without a tray, the close button minimizes the window. |
| Single instance | An abstract Unix socket |
| Fonts | The first installed font from a list, starting with Inter and Noto Sans. Fonts that lack Vietnamese letters, such as DejaVu Sans Mono, are used only when nothing else in the list is installed. |

Blur is hidden because X11 has no common way to ask for it (`CAN_BLUR`). The tray, file picker and sound use D-Bus or sockets, so GTK is not needed.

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
3. Give its color settings a role with `SettingField::color`, so they follow the theme.
4. Add its card and icon in `src/manager.rs`.
5. Add its text to `src/i18n/table.rs` in all six languages.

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

The clock, stopwatch and countdown share cat, dog, rabbit and bear frames. Click an illustrated add-on card to apply a frame or choose None to remove it. Each copy keeps its animal, pointer-tracking eyes and tail across template changes.

Hover over an animal in the large preview or on the desktop. Each ear responds separately, and the clickable area of the tail follows its motion.

| Animal | Idle | Hover | Click an ear | Click the tail |
|---|---|---|---|---|
| Cat | Flicks each ear, curls its tail and blinks slowly | Twitches its whiskers and turns its ears | Winks on that side and flicks the ear twice | Looks back and uncurls its tail |
| Dog | Wags in bursts, flaps its ears and pants | Pants and wags | Flaps one ear, then the other | Wags faster and sends up two hearts |
| Rabbit | Raises one ear at a time and bobs its tail twice | Wiggles its nose | Folds the ear and springs back | Bounces its cotton tail twice |
| Bear | Breathes slowly, nods and yawns | Blushes and squints | Nods off briefly | Tucks its tail and opens its eyes wide |

Each animal starts falling asleep after 30 seconds without interaction. A stationary pointer lets it rest. Move the pointer over its face, ears or tail to wake it. The clock, stopwatch and countdown keep running while the animal sleeps. An alarm or a ringing countdown wakes it immediately.

The cat peeks with the nearer eye, blinks and stretches its tail over 1.9 seconds. The dog shakes its ears and starts wagging over 1.5 seconds. The rabbit lifts the nearer ear first, twitches its nose and bobs its tail over 1.2 seconds. The bear yawns, nods off once more and wakes over 2.5 seconds. Moving the pointer again lets the gesture finish. Clicks still get an immediate response.

Turning off the eyes hides facial expressions. Ear and tail motions still work. Clicking an ear on the desktop also dismisses a ringing countdown. Preview clicks leave the countdown alone.

Clicks in the empty space around an add-on go to the window below.

### Music player

| Part | How it works |
|---|---|
| Playback | Reads and controls the Windows media session, or MPRIS players over D-Bus on Linux. It prefers a session that is playing, and estimates the position between updates because many apps report it rarely. |
| Sound wave | Captures the default output (WASAPI loopback, or the `.monitor` source of PulseAudio or PipeWire) and splits it into bands with a 2,048-sample FFT. The bass from the same FFT gives the beat. Capture stops while paused or hidden, and when neither the wave nor the beat is shown. |
| Lyrics | Looks up the song on LRCLIB one second after it settles and keeps results in memory only. |
| Cover | On Linux, read from a file or downloaded over HTTPS, up to 16 MB. Cropped to a square and reduced to at most 640 pixels. Browsers on Windows only provide about 80 to 150 pixels, so covers under 400 pixels also get an enlarged copy (`enlarge` in `session.rs`): bicubic, with jagged edges smoothed and then sharpened. This hides the blocks but cannot restore missing detail. Its most vivid color can be used for the wave, the accent and the background glow. |
| Drawing | `mod.rs` lays out and draws the panel; `art.rs` draws the cover and record, `tape.rs` the cassette, `wave.rs` the wave, `bar.rs` the seek bar and `backdrop.rs` the background. `motion.rs` holds the beat, the background drift and the song change. Settings and templates are in `settings.rs`. |

- **Display:** everything, wave only, or lyrics only. Wave only never contacts LRCLIB.
- **Layouts:** row (the default), big cover, vinyl record, cassette, text only, or lyrics beside the cover. Lyrics beside the cover becomes a row when the song has no lyrics.
- **Wave styles:** bars, mirrored bars, line, dots, hills, vibrating strings, a ring around the cover, a glowing line, or rising particles. The ring needs the big cover or vinyl layout. The wave has its own row or sits behind the content, where it cannot be used to seek.
- **Seek bar:** none (the default), thin, thick or wavy.
- **Background:** one color, a glow, a gradient, or the blurred cover. With a light theme, the cover is mixed with more of the background color so dark text stays readable.
- **Style choices are picked from pictures.** `Widget::pictured` lists the settings shown as cards and `Widget::choice_sample` draws each card with the widget's current colors.
- **Rotation:** one turn takes 8 seconds for the record, 7 for the cassette reels and 20 for a spinning cover. This is slower than real devices on purpose.
- **Settings without effect are hidden.** `music::relevant` decides this from the current choices.
- **Controls:** always shown or on hover. Wave only and lyrics only always use hover.
- **No lyrics:** the lyrics area is removed and the panel shrinks. In lyrics only, one line with the song title remains so the widget can still be found.
- **Pulse:** the bass is compared with its average over about the last second (`Beat`). A jump makes the big cover, record or cassette up to 3% larger and the background glow reach further down. The panel never changes size.
- **Moving background:** the glow or blurred cover drifts slowly by shifting texture coordinates, so no texture is rebuilt.
- **Song changes** take 0.6 seconds. The title and cover change separately, because the cover usually arrives later; the old cover stays for up to a second while waiting. The record lifts its arm and the cassette rewinds.
- **Still pictures:** each kind of motion has its own switch. When music stops, everything settles exactly on the still picture. A test compares every vertex. Templates keep these switches as they are.
- **Redrawing:** the panel redraws about 60 times a second while the wave, cover or lyrics are moving, about 20 times when only the beat is, and 8 times otherwise. The background drifts slowly enough for any of these. Small backward jumps in the reported position are ignored so lyrics do not flicker.
- **Templates:** Default, Compact (two lyric lines), Karaoke, Big wave, Big cover, Waves, Aurora, Halo, Vinyl, Cassette, Minimal, Lyrics, Neon, Night, Sunset and Fireflies.
- **Saved widgets keep their look.** The default of every style setting must reproduce the original panel.
- **Origin of the styles:** the ten templates from Big cover to Night follow the player themes of Otoha Music (ytmr). That project is GPL-3.0-only, so only the visual ideas were used and the drawing code was written from scratch. Do not copy code from it.

### File sharing

The computer sits in the middle and linked devices circle it. Drop files on a device to send them. Files from other devices appear in the bottom row, and dragging them out takes them. The calls between devices are described in [File sharing](SHARING.md).

| Part | Source |
|---|---|
| Shared state: devices, transfers, received files | `hub.rs` and `hub/`. One copy for the whole app, whatever the number of widgets. |
| Server, calls, zip files | `server.rs`, `api.rs`, `zip.rs` |
| Two computers | `key.rs` holds this computer's key and the encryption, `find.rs` finds others on the network, `dial.rs` and `peer.rs` are the calling side, `hub/peers.rs` decides who calls and remembers links |
| Other networks | `tunnel.rs` runs Cloudflare's tool, `hotspot.rs` and `hotspot/` broadcast Wi-Fi, `hub/ways.rs` opens and closes both |
| Web page for phones | `page.html`, filled in by `page.rs` with the theme colors and the phone's language |
| Saving files safely | `files.rs` |
| Choosing the address | `net.rs`. Cards with a way out to the network come first, and those of virtual machines are left out. The arrows below the QR code switch between addresses. |
| Firewall | `firewall.rs`, Windows only |
| Drawing and motion | `orbit.rs` draws, `stage.rs` moves |

- **Computers nearby** have a dashed outline until they are linked. Clicking one, or dropping files on it, starts linking: both screens show the same six digits. The widget shows a few of them; the widget's page lists all and takes an address when the network keeps computers from finding each other.
- **The QR card** has three ways in: the same Wi-Fi, over the Internet, and Wi-Fi made by the computer. The last two open only when the user presses the button. A small icon next to the computer's name shows that one is open.
- **Dropping on the middle** sends to the only device. With several devices, the files wait until you pick one. With none, the QR code appears and the first device to join gets them.
- **Sharing is one switch for the whole app.** On, ask first and the receive folder are shared settings, because there is one port and one folder.
- **Dragging out** offers copy and move, so the target decides as usual: a file manager moves within a drive and copies to another. A file that was moved or deleted leaves the row.
- **On Windows, all widgets stand still while files are dragged out,** because the system's drag loop runs on the UI thread.
- **Still pictures:** when nothing happens, the widget does not redraw. Turning off motion makes everything jump to its new place.
- **Firewall:** the page only reads the rules. **Allow** starts the app again with `--allow-firewall` and admin rights. That copy adds the rule and exits without opening a window.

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

## Color themes

There are six themes in `src/theme/palette.rs`: Graphite (the default), Indigo, Amber, Forest, Smoky rose and Paper, which is the only light one. A test requires text to have a contrast of at least 4.5:1 on every background of its theme, and secondary text 3:1. Never change a Graphite color: widgets placed before themes existed depend on them.

The current theme is a global, like the language. App code reads colors from `theme::colors()` and uses `theme::overlay(alpha)` for hover states and thin lines, which is white on dark themes and black on light ones. `theme::contrast(fill)` returns one of two fixed colors and does not depend on the theme.

### Widget colors

A color setting has a role, such as background, text or accent, instead of a fixed default. The theme turns the role into a color. Only changed values are stored, so a new theme applies to every color you have not chosen yourself, and nothing has to be converted.

Colors you chose, or that came from a template, never change. When they would clash with the theme, the widget's other colors come from Graphite instead (`palette_for` in `src/widget/mod.rs`):

- The widget has its own background. If the theme is light and its text is easier to read on that background, the theme's colors are used.
- The theme is light, and one of the chosen colors has a contrast below 3:1 with the theme's background.

A widget is drawn inside `theme::with(values.palette(), …)`, so parts without a setting, such as clock ticks and hover buttons, match the widget rather than the app.

### First launch

When there is no configuration file yet, the manager window shows a welcome page to choose a language and a theme. Choices apply and are saved immediately. The page returns on the next launch until you click the button at the bottom. With `--tray`, it waits until the window is opened.

## Configuration

Settings are stored in `%APPDATA%\TomoWidget\config\config.json`, or `~/.config/tomowidget/config.json` on Linux. Set `TOMOWIDGET_CONFIG_DIR` to use another folder for testing. The app still allows only one running copy.

The current format is version 7. Files from versions 2 to 6 are upgraded automatically, and the original is first saved beside it, for example as `config.v6.json`. A file that is damaged or older than version 2 is also saved, then replaced with defaults. Existing backups are never overwritten. A file from an unknown version is left alone and reported as an error.

`share.json` in the same folder belongs to file sharing: received files still in the widget's row, this computer's own key and the linked computers. Linked phones are not saved. The file holds a private key, so do not copy it to another computer.

`theme` and `welcomed` were added without a new version. A file without them means Graphite and a user who does not need the welcome page.

## Languages

Vietnamese is both the default language and the lookup key for translations. Wrap new text in `t("…")` or `tf("… {}", value)`, then add a row to `src/i18n/table.rs`. A test fails if a string is missing from the table. Chinese, Korean and Japanese use fonts included with Windows, or Noto Sans CJK and similar fonts on Linux.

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

Six tests are ignored by default, and a seventh on Linux. Five use real data from this computer: `real_data`, `real_session`, `real_control`, `real_sound` and `real_lookup`. `real_control` changes what is playing, and `real_lookup` contacts LRCLIB. Run one by name:

```powershell
cargo test real_session -- --ignored --nocapture
```

`real_manager`, on Linux only, asks NetworkManager to check the settings for the computer's own Wi-Fi and broadcasts nothing.

The last one, `serve_the_page`, serves the sharing page with sample files for half an hour so you can open it in a browser on this computer. Set `TOMOWIDGET_SHARE_BIND` to `127.0.0.1` to keep the real app from listening on the network while you test.

### Linux build image

`tools/linux/Dockerfile` has everything needed to build, test and package the Linux version. It uses Ubuntu 22.04 so the app runs on any system with glibc 2.35 or later. With Docker, this works on Windows too, and build files stay in a volume away from `target`:

```powershell
docker build -t tomowidget-linux tools/linux
```

```powershell
docker run --rm -v "${PWD}:/src" -v tomowidget-target:/target tomowidget-linux bash -c "cargo test --locked && cargo build --release --locked && python3 tools/package.py"
```

The packages are in `/target/dist` inside the volume.

### Release

1. Set the version in `Cargo.toml`, `README.md` and this page, update `docs/release-notes.md`, then commit and push.
2. Push a tag with the same version, for example `v0.3.0`.

GitHub Actions (`.github/workflows/release.yml`) then runs the tests and Clippy and builds the app on Windows and in the Linux image. It publishes the release only when both succeed. `tools/package.py` makes the `.zip` file on Windows, or the `.tar.gz` and `.deb` files on Linux, and collects the license texts of every library in the app. To make the same package on your computer, run it after a release build:

```powershell
python tools/package.py
```

The result is in `target\dist`. On Windows, the C runtime is linked into the `.exe` (`.cargo/config.toml`), so it does not need the Visual C++ Redistributable.

## Status

The clock, countdown, stopwatch, music and AI widgets, shared alarms, templates, add-ons, multiple screens and six languages are working in 0.3.0. File sharing with phones and between computers is new and not released yet.

### Not built yet

- [ ] **More ways to share files.** With an Android app, and over Bluetooth.
- [ ] **Widgets from outside the app.** The manifest and settings schema are already plain data so they can be loaded from a package, but there is no package format, loader or isolation yet.
- [ ] **Widget store.** Depends on external widgets.
- [ ] **Installer, code signing and automatic updates.** On Windows the app is a single unsigned `.exe`; on Linux there is a `.deb` but no package repository.

### Open question

- [ ] **Logo permission.** No permission has been requested from Anthropic, OpenAI or Google. See [the logo notes](../assets/logos/README.md), currently in Vietnamese.

### Not verified yet

- [ ] Music control with the Spotify desktop app.
- [ ] The sound wave after changing speakers during playback on Windows.
- [ ] Lyrics without timestamps in the running app.
- [ ] The latest lyric scrolling with a real song. It has been checked by automated tests, and an earlier build was recorded with sample lines.
- [ ] Hover controls and the music seek bar with a real mouse. They are covered by automated tests.
- [ ] The music pulse and song changes with real songs. They were checked with a generated drum track and made-up songs.
- [ ] Lyrics beside the cover with a real song. The layout has been checked with sample lines.
- [ ] The music player on Linux with real sound and lyrics. Eight templates have been checked on a virtual screen with a sample MPRIS player.
- [ ] File sharing with a real phone in the long run: large files, and leaving the browser in the middle. Linking and sending have been tried by hand.
- [ ] Two real computers on a real Wi-Fi network. Linking and transfers have been checked between Windows and a Linux container, and finding each other between copies on one computer and between containers.
- [ ] File sharing over the Internet with a real phone on another network. On Windows, sending and receiving through a real tunnel has been checked from the same computer. The Linux version has only been tested with a stand-in for `cloudflared`.
- [ ] A phone joining the computer's own Wi-Fi. On Windows, broadcasting has been checked with one Wi-Fi card (MediaTek MT7920), without a device joining. On Linux, a real NetworkManager (1.36) has accepted the settings, but nothing has been broadcast yet.
- [ ] Dragging files in and out on Windows with a real mouse. On Linux it was tested with a mouse on a virtual screen, with Thunar and PCManFM-Qt.
- [ ] The **Allow** button for the Windows firewall. Reading the rules has been checked.
- [ ] Linux on a real desktop. It has been tested in containers with a virtual X11 screen (openbox and the Xfce panel) and software rendering, not on GNOME or KDE, on Wayland, on several monitors, or with a real graphics card.
- [ ] On Linux: the file picker, alarm sounds, and covers downloaded over HTTPS.

### Known limitations

- Linux: no background blur, no native Wayland, x86-64 only.
- The sound wave reacts to every app, because it captures the whole output device.
- Antigravity's log format is undocumented and Claude Code's `get_usage` is experimental. Either can change without notice.
- Music redraws at about 60 frames a second and uses noticeable CPU while playing: 8% to 26% of one core in short tests with one widget. With the wave off, a pulsing cover needs about 3 points of one core more than a still one.
