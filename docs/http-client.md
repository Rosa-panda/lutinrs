# HTTP client: how it works and how to check it on a device

`network::HttpRequest` is the library's HTTP client. This page is for the
agent or person who changes it or checks it on an Android 15 device.

## Layout

| File | Job |
| --- | --- |
| `src/network/http.rs` | The public `HttpRequest`/`HttpResponse`, defaults, URL and redirect rules |
| `src/network/client.rs` | The engine: pool decisions, HTTP/1.1 or HTTP/2 per connection, redirects, cookies, decoding, resume. Host-tested with scripted servers |
| `src/network/h2.rs`, `hpack.rs` | HTTP/2 framing, flow control and header compression |
| `src/network/inflate.rs` | gzip, zlib and raw deflate decoding |
| `src/network/cookies.rs` | `CookieJar` (RFC 6265) |
| `src/network/response.rs` | HTTP/1.1 response parsing, sinks, the time `Budget` |
| `src/network/android_client.rs` | Real sockets: JSSE TLS or plain TCP, ALPN, the idle pool, the watcher thread |

Everything above `android_client.rs` runs on the host in
`cargo test --lib network::`.

## Rules worth knowing

- Time: a total limit (15 s for `send` with an in-memory body, none for
  streamed uploads and downloads) and an idle limit (30 s without any bytes
  moving). A watcher thread closes the socket when either runs out or the
  caller cancels, so a read never outlives the budget.
- Resume: only GET, only when the server sent a strong `ETag` or a
  `Last-Modified`, and never when the caller set `Range`, `If-Range` or
  `Accept-Encoding` themselves. Each resume needs new progress; at most 8.
  A `200` in place of `206` means the file changed: a memory or file
  download starts over, a writer gets an error.
- Pool: 4 idle connections per origin, 16 in all, 60 s. A POST, or any
  upload that cannot be sent again, only gets a connection idle for 2 s or
  less. An idle HTTP/1.1 connection is probed before reuse.
- Cleartext `http://` follows the app's own network security config
  (`uses_cleartext_traffic` in the APK manifest settings, or a
  `domain-config`).
- TLS verification is the platform's, with HTTPS host name checks. It is
  never relaxed.

- A TLS read that fails with `BAD_DECRYPT` or `BAD_RECORD_MAC` means the
  encrypted bytes changed on the way to the device (a proxy, a tunnel, the
  link). Flipping one bit in a relay reproduces it. The damaged record is
  never delivered; the client reconnects and resumes like any other break.

## Device checks (Android 15)

All seven passed on the API 35 x86_64 emulator on 2027-01-01, with local and
public servers. On an arm64 phone (API 37, kernel 6.6) large downloads,
server resets, HTTP/2, reuse, gzip and uploads passed; the network drop was
not repeated there, since it also cuts wireless adb. For a repeatable run, serve a file
from the computer (`10.0.2.2` on the emulator, `adb reverse` on a phone) and
cut the connection in the server instead of depending on a distant host.

Use an app with `INTERNET`. Run each on a worker thread and print the
`Display` of any error.

1. Large download: `download_to_file` of a file of 64 MiB or more from a
   server with `ETag` (any static file host). Expect success and the right
   size; `HttpResponse::resumed` says how many times it resumed.
2. Network drop: start the same download, then
   `adb shell svc wifi disable`, wait 10 s, `adb shell svc wifi enable`
   (or switch mobile data). Expect success with `resumed >= 1`. With the
   network off for more than 30 s, expect `Error::Connection` whose text
   gives the bytes received, the time and the number of connections.
3. HTTP/2: a GET to a site that offers h2 (most CDNs). Expect
   `http_version == "HTTP/2"`; with `.http2(false)`, `"HTTP/1.1"`.
4. Reuse: two GETs to the same origin in a row. Expect
   `connection_reused == true` on the second.
5. gzip: a GET to an endpoint that compresses. Expect
   `decoded == Some("gzip")` and readable text.
6. Cleartext: an `http://` URL with `uses_cleartext_traffic = false`.
   Expect `Error::Platform` naming the setting; with it `true`, a response.
7. Cancel: set the cancel flag mid-download. Expect `Error::Canceled`
   within a second and no published file.
