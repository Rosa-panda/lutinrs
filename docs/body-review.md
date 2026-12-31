# Reviewing a client's request and response bodies

`native::body_review` connects two apps on the same Android device over a local socket. The client presents one UTF-8 body, waits for the user, and receives one decision (keep, replace, cancel). It works inside the client's own code; it is not a proxy and does not touch Android's TLS settings. To intercept other apps' traffic use `native::tun_relay` (VPN) or `native::root`.

## Client

The body is any UTF-8 text (JSON, form data, plain text). On the review device, start a desk and give its pairing code to the client; anyone holding the code can pair while the desk is open. The client needs `INTERNET` for the HTTPS POST, not for the local review channel.

Call the following on a worker. It posts after the request review and returns the response after the second review. Replace the POST with your own API call. For JSON use `BodyKind::Json`; the channel does not parse it.

```rust
#[cfg(target_os = "android")]
fn reviewed_text_post(
    code: &str,
    url: &str,
    draft: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Option<(u16, String)>, Box<dyn std::error::Error>> {
    use lutin_android_bridge::{
        native::body_review::{review, BodyKind, Direction, ReviewAnswer},
        network,
    };
    use std::{io, sync::atomic::Ordering, time::Duration};

    let present = |side, body: &str| -> io::Result<Option<String>> {
        if cancel.load(Ordering::Acquire) { return Ok(None); }
        let answer = review(code, "draft", side, BodyKind::Text, body, Duration::from_secs(90))?;
        if cancel.load(Ordering::Acquire) { return Ok(None); }
        Ok(match answer {
            ReviewAnswer::Original => Some(body.to_owned()),
            ReviewAnswer::Replace(next) => Some(next), // empty is a valid edit
            ReviewAnswer::Cancel => None,
        })
    };
    let url = network::ascii_https_url(url)?;
    let Some(request) = present(Direction::Request, draft)? else { return Ok(None) };
    let response = network::post_https(&url, "text/plain", request.as_bytes(), cancel)?;
    let body = std::str::from_utf8(&response.body)?;
    Ok(present(Direction::Response, body)?.map(|edited| (response.status, edited)))
}
```

A canceled or failed response review does not undo an earlier server write; retrying the POST sends it again. `review` is a blocking operation with its own deadline; the cancellation flag in the example is checked between stages, not while waiting for a person.

## Desk

- Call `ReviewDesk::open()` on a worker and keep the desk while reviewing. `code()` is its pairing code; opening a new session creates a new code.
- Poll `pending()` while the review page is visible. Bind an editor to one `PendingReview.id`, not the row index. The label is the client's text; `peer_uid` is the client's UID as reported by the kernel.
- Answer with `answer(id, ReviewAnswer::Replace(edited))`, `Original` for no edits or `Cancel` to stop. A successful `answer` queues a decision, not proof that the client consumed it.
- Dropping the desk closes the local sockets. An unanswered request ends with the client's timeout, not with approval.

A desk lasts 15 minutes, binds to its first successfully paired client UID and supports up to eight in-flight exchanges. The timeout for an individual exchange is at most five minutes. Each original or edited body is limited to 1 MiB. SELinux policy on some devices blocks socket IPC between apps; the call then fails.
