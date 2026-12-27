# File sharing

This page describes how the file sharing widget talks to other devices. For the widget itself, see [File sharing](DESIGN.md#file-sharing) in the system design.

- [Overview](#overview)
- [Getting in](#getting-in)
- [Calls](#calls)
- [Sending a file to the computer](#sending-a-file-to-the-computer)
- [Getting a file from the computer](#getting-a-file-from-the-computer)
- [Safety](#safety)
- [Limits](#limits)

## Overview

The computer runs a small HTTP/1.1 server. A phone opens its web page in a browser and needs no app. The page is a client like any other: it uses only the calls below.

The server listens on TCP port 47820, or on the first free port of the next nine. It is open only while sharing is on and a sharing widget is showing. When the last widget is hidden, transfers in progress finish first, then the port closes.

Traffic is **not encrypted**. Browsers reject certificates that a computer signs for itself, so the page has to use plain HTTP. Anyone who can listen in on the network can read the files. Use it on networks you trust.

## Getting in

The QR code holds a link such as `http://192.168.1.20:47820/#c=k3v9…`. The part after `#` is a one-time code, which browsers never send in the address. The page reads it and calls `pair`.

| Way in | What happens |
|---|---|
| With a valid code | The device is linked at once. |
| Without a code | The widget asks the user to allow or refuse the device. The question disappears after 90 seconds. |

A linked device gets a random token in a cookie named `tomo`. The cookie is `HttpOnly` and `SameSite=Strict` and lasts 7 days, but the computer keeps the token only in memory. It forgets every device when sharing is turned off or the app closes.

A code works once and expires after 3 minutes. After five wrong codes, an address has to wait for a minute. An address the user refused has to wait for a minute as well.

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

## Safety

- **Other websites cannot use the server.** The `Host` header has to be an IP address or `localhost`, which stops DNS rebinding. Calls that change something need a matching `Origin` and the `X-Tomo` header.
- **File names from other devices are cleaned.** Folders outside the receive folder, reserved names on Windows, control characters and characters that hide the real extension are removed.
- **Nothing is overwritten.** A second `photo.jpg` becomes `photo (2).jpg`. A file is written with the ending `.tomopart` and renamed when it is complete. If the app closes in the middle, leftovers older than a day are deleted when a sharing widget is next shown.
- **Received files are never opened by the app.** On Windows they are marked as coming from the internet, so Windows and Office show their usual warnings.
- **Files are offered one device at a time.** A device can only get what was dropped onto it, and only see its own batches.
- **The firewall is changed only by the user.** On Windows, **Allow** on the widget's page starts the app once with admin rights, after Windows asks. It adds one incoming rule for this app that covers TCP and the local network only, and turns off rules that block it.

## Limits

| What | Limit |
|---|---|
| Linked devices | 8. The one that has been away longest makes room for a new one. |
| Devices waiting for an answer | 3 |
| Connections | 96, and 24 from one address |
| One request body | 9 MB for a piece, 1 MB for JSON |
| Files | 5,000 in one batch to the computer, 50,000 in one folder from it |
