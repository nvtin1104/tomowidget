# File sharing

This page describes how the file sharing widget talks to other devices. For the widget itself, see [File sharing](DESIGN.md#file-sharing) in the system design.

- [Overview](#overview)
- [Getting in](#getting-in)
- [Calls](#calls)
- [Sending a file to the computer](#sending-a-file-to-the-computer)
- [Getting a file from the computer](#getting-a-file-from-the-computer)
- [Between two computers](#between-two-computers)
- [From other networks](#from-other-networks)
- [Safety](#safety)
- [Limits](#limits)

## Overview

The computer runs a small HTTP/1.1 server. A phone opens its web page in a browser and needs no app. The page is a client like any other: it uses only the calls below.

The server listens on TCP port 47820, or on the first free port of the next nine. It is open only while sharing is on and a sharing widget is showing. When the last widget is hidden, transfers in progress finish first, then the port closes.

Traffic with a **browser on the same network is not encrypted**. Browsers reject certificates that a computer signs for itself, so the page has to use plain HTTP. Anyone who can listen in on the network can read the files. Use it on networks you trust, or let the computer make [its own Wi-Fi](#wi-fi-made-by-the-computer).

Traffic **between two computers** that run TomoWidget is encrypted with TLS 1.3. Both kinds use the same port: a connection that starts with the byte `0x16` is TLS, anything else is plain HTTP.

## Getting in

The QR code holds a link such as `http://192.168.1.20:47820/#c=k3v9…`. The part after `#` is a one-time code, which browsers never send in the address. The page reads it and calls `pair`.

| Way in | What happens |
|---|---|
| With a valid code | The device is linked at once. |
| Without a code | The widget asks the user to allow or refuse the device. The question disappears after 90 seconds. |

A linked device gets a random token in a cookie named `tomo`. The cookie is `HttpOnly` and `SameSite=Strict` and lasts 7 days, but the computer keeps the token only in memory. It forgets every device when sharing is turned off or the app closes.

A code works once and expires after 3 minutes, or after 10 minutes when it goes [over the Internet](#over-the-internet). After five wrong codes, an address has to wait for a minute. An address the user refused has to wait for a minute as well.

## Calls

Paths start with `/api/1`. Every call except `pair` needs the cookie and otherwise returns 401. Every call that is not `GET` or `HEAD` needs a header named `X-Tomo` with any value.

| Call | Body or query | Answer |
|---|---|---|
| `POST pair` | `{"name", "kind", "code"}`. `kind` is `phone`, `tablet` or `computer`. Leave out `code` to ask the user. | 200 with the cookie, or 202 `{"ask"}` |
| `POST pair` | `{"ask"}` from the answer above | Waits up to 15 seconds: 200, 202 to ask again, or 403 |
| `GET state` | `?since=` the last `version` | Waits up to 15 seconds for news: `{"version", "host", "you", "offers"}` |
| `POST send` | `{"key", "files": [{"name", "size", "time", "path"}]}` | `{"batch", "ids", "ask"}` |
| `GET files/{id}` | | `{"at"}`: how many bytes have arrived |
| `PUT files/{id}` | `?at=` position; the body is the next piece | `{"at", "done"}` |
| `GET get/{offer}/{row}` | `?view` shows a picture without counting it as downloaded | The file |
| `GET get/{offer}/all` | | Everything in the offer as one zip file |
| `POST cancel` | `{"id"}` of a batch or an offer | 204 |
| `POST name` | `{"name"}` | 204 |
| `POST leave` | | 204, and the device is no longer linked |

`pair` can also fail with `{"error"}`: `code` for a wrong or old code (403), `refused` (403), `wait` after too many wrong codes (429), or `crowded` (503).

`state` uses long polling instead of Server-Sent Events, because not every tunnel passes those on.

An offer is one drop onto a device:

```json
{ "id": 12, "done": false, "rows": [
  { "name": "photo.jpg", "size": 48213, "folder": false, "done": false, "gone": false, "image": true }
] }
```

`gone` means the file was moved or deleted on the computer.

## Sending a file to the computer

1. Call `send` with every file. `time` is the modification time in milliseconds since 1970. `path` is the path inside a folder that is being sent, including the file name. `key` is any text that is unique to this batch: calling again with the same key returns the same batch instead of creating a second one.
2. If `ask` is true, the user has to accept first. Until then, `files/{id}` returns 409 with `"ask": true`.
3. `PUT` each file in pieces of up to 8 MB, each starting where the last one ended. An empty file needs one empty piece.

If the connection drops, call `files/{id}` to learn the position and go on from there. A piece that starts at the wrong position returns 409 with the right one. The computer keeps an unfinished batch for 10 minutes after its last byte.

| Status | Meaning |
|---|---|
| 409 | Not accepted yet (`ask`), another request is writing this file (`busy`), or the position is wrong |
| 410 | The batch was canceled or has expired |
| 413 | The list of files is empty or has more than 5,000 entries |
| 507 | The disk is full (`full`) or the receive folder cannot be written to (`folder`) |

## Getting a file from the computer

`get` supports `Range`, `ETag` and `If-Range`, so a browser can continue a download. If the file changed in the meantime, it starts again from the beginning.

A folder arrives as a zip file. It is written while it is sent, without compression and without a temporary file. Its size is known beforehand, so the browser can show progress. A zip download cannot be continued.

## Between two computers

Every copy of TomoWidget has its own key pair (ECDSA P-256) and a certificate it signed itself. The SHA-256 of that certificate is the computer's **key**. Both sides of a connection show their certificate, so each knows which computer is at the other end without a cookie or a password.

### Finding each other

While sharing and **Find other computers on the network** are on, each computer sends a short greeting to the multicast group `239.255.47.82`, UDP port 47820: three times in the first two seconds, then every 5 seconds. It does not leave the local network.

```json
{ "tomo": 1, "key": "first 32 hex digits of the key", "name": "LAPTOP", "kind": "computer", "port": 47820 }
```

A computer that hears a new one answers it directly. Port 0 means goodbye. A computer that has been silent for 16 seconds is taken off the widget.

Greetings are not signed and anyone can fake one. They only supply an address. Which computer it really is gets checked when connecting. If the network blocks multicast, type the other computer's address on the widget's page instead.

### Linking for the first time

The computer that calls is A, the other one is B.

1. A makes up a random 32-byte number and sends `POST meet` with its name and the number's SHA-256 (`commit`).
2. B answers with its own random number (`nonce`).
3. A sends `POST meet` with its number (`open`). B checks it against the SHA-256.
4. Both compute six digits from the two keys and the two numbers, and show them. The user compares the screens, confirms on A and allows on B.

If someone sits in between, the two computers see different keys, so the digits differ. Because A commits to its number first, neither side can try out numbers until the digits match. A forger has one chance in a million per attempt, and an address that was refused has to wait for a minute.

After that, each computer remembers the other's key, and they connect without asking. **Disconnect** forgets the key on both sides, or on the other side the next time the two meet.

### Staying connected

One computer calls and the other answers, so only one of them has to be reachable through its firewall. When both could call, the one with the lower key goes first and the other waits 3 seconds. The caller pushes its own files and fetches those of the other side, over up to three connections at a time in each direction.

These calls need the key of a linked computer:

| Call | Body or query | Answer |
|---|---|---|
| `POST meet` | `{"name", "kind", "port", "commit"}` | `{"name", "kind", "port", "nonce"}`, or 409 when both invited each other and the other invitation counts |
| `POST meet` | `{"open"}` | Waits up to 15 seconds: 200, 202 to ask again, or 403 |
| `POST join` | `{"name", "kind", "port", "keys"}`. `keys` are the batches the caller is still sending. | The other side's greeting. 401 means the link was forgotten. |
| `GET look/{offer}` | | `{"key", "files"}`, in the form that `send` takes |
| `GET get/{offer}/{row}/{piece}` | | One file of the offer. Supports `Range`. |
| `POST skip` | `{"id"}` of a file | The caller cannot read this file and goes on with the next |
| `POST asked` | `{"id"}` of an offer | The caller's user is being asked first |
| `POST got` | `{"id", "lost"}` | The offer has arrived. `lost` means some files were missing. |
| `POST refuse` | `{"id", "why"}`: `refused`, `many`, `theirs` or `lost` | The offer will not be fetched |
| `POST leave` | | Forgets the link |

`state`, `send`, `files` and `cancel` work as they do for a phone.

- **Folders keep their structure** instead of becoming a zip file. Empty folders inside are not sent.
- **An interrupted transfer goes on where it stopped** once the connection is back, for up to 24 hours. If the receiving app was closed in between, the unfinished file starts over. If the sending app was closed, the transfer is gone.
- **A file that changes while it is being sent is skipped,** because its two halves would not fit together.
- **Files for a computer that is off** wait until it is back, as long as the sending app stays open.

## From other networks

Both ways below are off until the user opens them on the QR card or on the widget's page. They close when sharing is turned off, when the app closes, or after 30 minutes without use.

### Over the Internet

The app runs [`cloudflared`](https://github.com/cloudflare/cloudflared), Cloudflare's own free tool, which the user installs once. It opens a **quick tunnel**: a random `https` address under `trycloudflare.com` that leads to the port on this computer and needs no account. The QR code then holds that address.

```
cloudflared tunnel --config <own file> --no-autoupdate --protocol auto --grace-period 1s --metrics 127.0.0.1:<port> --url http://127.0.0.1:<sharing port>
```

1. `/quicktunnel` on the metrics port gives the address, and `/ready` tells when the tunnel is connected.
2. The app waits until the new name is in DNS before it shows the QR code. A phone that asks too early is told the name does not exist, and its network remembers that for a minute. For the same reason the app asks the name servers of `trycloudflare.com` directly. In tests, opening took between 6 and 38 seconds.
3. `cloudflared` ends with the app, even when the app crashes: through a job object on Windows and a parent-death signal on Linux.

Requests from the tunnel follow stricter rules:

- They are accepted only from this computer itself, only with the tunnel's current host name, and only with an `https` origin.
- Without a valid code, a device is refused. The widget does not ask the user, because the address is public.
- The address in `CF-Connecting-IP` is the one that has to wait after wrong codes.
- The cookie is also marked `Secure`.
- Closing the tunnel unlinks the devices that came through it, because the next tunnel has another address.

**Cloudflare can read the files.** The connection is encrypted up to Cloudflare and from there to this computer, but not from end to end. Quick tunnels are meant for testing, come without any promise that they work, and Cloudflare refuses new ones for a while after too many in a short time.

### Wi-Fi made by the computer

The phone joins a network that this computer broadcasts, so nothing else is needed. The name is `TomoWidget-` and four characters. The password has ten random characters and is new every time. The QR card has two steps: the first code joins the Wi-Fi, the second opens the page. The card moves on by itself when a device joins.

| | Windows | Linux |
|---|---|---|
| Made with | Wi-Fi Direct, in the mode for devices that do not know it | NetworkManager, as a temporary connection bound to the app |
| Address of the computer | `192.168.137.1` | Chosen by NetworkManager, usually `10.42.0.1` |
| Current Wi-Fi | Stays connected, but may drop for a moment | Ends while broadcasting, unless there is a second Wi-Fi card |
| Internet for the phone | No | Through the computer, if it has another connection |

Windows needs no admin rights for this. On Linux, the system decides who may share a connection; most desktops allow it for the user who is signed in at the screen. The Wi-Fi card limits the number of devices, often to 8.

## Safety

- **Only linked computers get past the first step.** An unknown key can only call `meet` and `leave`; everything else returns 401. The keys and this computer's private key are in `share.json`. On Linux only the user can read that file.

- **Other websites cannot use the server.** The `Host` header has to be an IP address, `localhost` or the open tunnel's name, which stops DNS rebinding. Calls that change something need a matching `Origin` and the `X-Tomo` header.
- **File names from other devices are cleaned.** Folders outside the receive folder, reserved names on Windows, control characters and characters that hide the real extension are removed.
- **Nothing is overwritten.** A second `photo.jpg` becomes `photo (2).jpg`. A file is written with the ending `.tomopart` and renamed when it is complete. If the app closes in the middle, leftovers older than a day are deleted when a sharing widget is next shown.
- **Received files are never opened by the app.** On Windows they are marked as coming from the internet, so Windows and Office show their usual warnings.
- **Files are offered one device at a time.** A device can only get what was dropped onto it, and only see its own batches.
- **The firewall is changed only by the user.** On Windows, **Allow** on the widget's page starts the app once with admin rights, after Windows asks. It adds one incoming rule for this app that covers the local network only, for TCP (files) and UDP (finding other computers), and turns off rules that block it.

## Limits

| What | Limit |
|---|---|
| Linked devices | 8. The one that has been away longest makes room for a new one. |
| Devices waiting for an answer | 3 |
| Connections | 96, and 24 from one address |
| One request body | 9 MB for a piece, 1 MB for JSON (9 MB from a linked computer) |
| Files | 5,000 in one batch to the computer, 50,000 in one folder from it, 50,000 in one drop between computers |
| Computers nearby | 32 are remembered; the widget shows the first few, its page shows all |
