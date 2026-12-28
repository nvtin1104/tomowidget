# Handoff: file sharing

Written on 28 December 2026 for whoever continues this work. It covers what is not in the code or the other pages: where the work stands, what was decided, and what went wrong along the way. Delete this file once the branch is merged and the last phases are done.

- How the widget is built: [File sharing](DESIGN.md#file-sharing) in the system design
- How devices talk to each other: [File sharing](SHARING.md)
- What has not been tried for real: [Not verified yet](DESIGN.md#not-verified-yet)

## Where it stands

All work is on the branch `claude/chia-se-file`. It starts from the color theme and music work (`claude/theme-va-nhac-ad5ab3`), so it contains both and is ahead of `main` (`536f0a3`, version 0.3.0). The branch is on GitHub but not merged, and the version number has not changed.

| Phase | What | State |
|---|---|---|
| 1 | Phone and computer on the same Wi-Fi, with a QR code and a web page | Done. The user tried it with a phone. |
| 2 | Two computers, encrypted, with a six-digit check | Done. The user confirmed it works. |
| 3 | Other networks: Cloudflare tunnel, and Wi-Fi made by the computer | Code done. **Waiting for the user to try it with a phone.** |
| 4 | Android app | Not started |
| 5 | Bluetooth | Not started |

At `08e3a3b`, formatting and Clippy are clean. 236 tests pass on Windows and 239 in the Linux image, and the release build works on both. `tools/package.py` was not run again after phase 3.

### What to ask about phase 3

1. Does a phone join the computer's own Wi-Fi, and does the card move on to the second code by itself? No device has ever joined it. If the card stays on the first code, look at `hotspot/windows.rs`: the `ConnectionRequested` event, then `FromIdAsync`. **Đã vào Wi-Fi** below the code moves on by hand.
2. Does the page open at `192.168.137.1`? If not, the firewall is the first suspect: **Cho phép** on the widget's page.
3. Does the tunnel work from mobile data? Cloudflare answered "429, too many" after about 15 tunnels in 20 minutes of testing, and was still refusing at the last try. It is not known how long that lasts. The widget shows a message for it.

## Next phases

The user approved this plan. After each phase, stop and let them try it before starting the next.

### Phase 4: Android app

Flutter, in a new folder `mobile/`. Android first, iPhone later.

- **Show pictures of the screens before writing code.** The main screen uses the same orbit as the widget.
- Scan a QR code once, then stay linked. The connection is encrypted like the one [between two computers](SHARING.md#between-two-computers), so the app would use those calls rather than the browser's.
- Send from the Share button of any app, continue with the screen off, receive while the app is closed, and save pictures to the gallery.
- One scan both joins the computer's Wi-Fi and links the phone.
- Release as an APK. From 2027 Google plans to extend its developer verification worldwide, which would make unregistered APKs harder to install. Check the current rules before the release.

Ask before downloading the tools: Flutter (about 1.8 GB), Android SDK 36, the NDK and Gradle (a few more GB). They go into a folder of their own. The Android SDK and virtual device already on the user's computer belong to something else and must stay as they are.

### Phase 5: Bluetooth

Send to and receive from paired Android phones and computers with Object Push. Build a small probe first: Microsoft's documentation does not say clearly whether a normally installed app may do this. iPhones cannot exchange files this way.

## Decisions already made

| Question | The user's choice |
|---|---|
| Look | Orbit: the computer in the middle, devices around it |
| Other networks | Cloudflare quick tunnel, and Wi-Fi made by the computer |
| Phone | Web page first, then a separate app |
| App | Android first, iPhone later, one Flutter code base |
| Bluetooth | Last |

## Working rules

The user set these for this work:

- Never close or overwrite the TomoWidget they are using, and do not touch its configuration. Test with a copy that has its own `TOMOWIDGET_CONFIG_DIR` and its own single-instance lock. Stop only processes you started.
- Do not merge, push, change the version or release. Report first.
- One commit per part. Commits and documentation in English, code comments in Vietnamese. Interface text is Vietnamese inside `t("…")`, with a row for all six languages.
- Talk to the user in Vietnamese and say what has not been verified.
- Ask before anything that downloads, installs, opens the computer to the Internet, turns on its Wi-Fi hotspot, changes the firewall or borrows the mouse. The permission given for phase 3 tests covered only those tests.
- The app is proprietary. New libraries need a permissive license, and `tools/package.py` must still find their license texts.
- Leave the other worktrees and other projects' Docker containers alone.

## Testing

A test copy and a real copy cannot run together unless the single-instance name in `src/platform/windows.rs` (`TomoWidget.show`) differs. Change it only in a copy of the source, never in the repository.

- `TOMOWIDGET_SHARE_BIND=127.0.0.1` keeps a test copy off the network, so Windows shows no firewall question.
- `target/thu/` holds the build the user is trying, with its own configuration and a starter script. Git ignores it. Check that it is not running before you replace it. After the first run its `share.json` holds a private key, so give a second computer the `.zip` file, not the folder.
- The helper scripts are not in the repository. They are in `share-tools` in the shared notes folder of these Claude sessions: a build with test hooks, a pretend phone, a pretend `cloudflared`, screenshots, and tests between Windows and a Linux container. The README there explains them.
- In the Linux image there is no `rustfmt`. Do not edit `src` while the container compiles from it.

## Traps

- **DNS remembers "not found" for a minute.** Asking a public resolver for a new tunnel name too early made one opening take 65 seconds. That is why `tunnel.rs` asks the zone's own name servers and trusts only authoritative answers. Cloudflare itself took between 1 and 25 seconds to publish a name in tests.
- **Lint on both systems.** Code used on only one system compiles cleanly on the other and then fails there as dead code. This happened with `Snag::InUse` and `Snag::Manager`.
- **Line endings:** almost every file is CRLF in the working tree; `tools/linux/*` is LF. `cargo fmt` and scripts can mix them, so check `git diff --stat` before committing.
- **Two copies starting within about three seconds** crashed the AMD graphics driver on the test computer. Start them apart.
- **Dragging out on Windows** stops all widgets while it lasts. The drag loop of the system runs on the UI thread.

## Loose ends

- The default name "Trình phát nhạc" is missing from `DEFAULTS` in `src/i18n.rs`, so music widgets keep their Vietnamese default name in other languages.
- `docs/release-notes.md` still describes 0.3.0. The next release needs entries for the color themes, the welcome page, the livelier music player and file sharing.
