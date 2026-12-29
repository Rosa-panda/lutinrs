# Reviewing a debug client's request and response bodies

`native::body_review` connects two cooperating apps on the same Android device. A client deliberately presents one UTF-8 body, waits for the user, and receives one decision. It never installs a proxy, hooks another process or changes Android's TLS settings. This is separate from VPN connection approval.

## Client

Use a development build with a visible opt-in and a non-sensitive test endpoint that accepts and returns UTF-8 plain text. On the review device, start a desk and transfer its current pairing code privately to your client. Do not store the code in a URL, file, log, source tree or release build. The client needs `INTERNET` for the HTTPS POST, not for the local review channel.

Call the following on a worker. It posts only after the request review, and returns the response to the caller only after the second review. Replace the POST with your own ordinary API call if needed. For JSON use `BodyKind::Json` and validate the final schema before sending or consuming anything.

```rust
#[cfg(all(target_os = "android", debug_assertions))]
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

A canceled or failed response review does not undo an earlier server write. Never retry a POST automatically. `review` is a blocking operation with its own deadline; the cancellation flag in the example is checked between stages, not while waiting for a person.

## Desk

- On an explicit user action, call `ReviewDesk::open()` on a worker and retain the desk while reviewing. Display its `code()` only on demand. Opening a new session creates a new pairing code.
- Poll `pending()` while the review page is visible. Bind an editor to one `PendingReview.id`, not the row index. Render the label as untrusted text and identify the client by the kernel-reported `peer_uid`.
- Show a preview, keep a draft separate from the original, and call `answer(id, ReviewAnswer::Replace(draft))` only after confirmation. Use `Original` for no edits and `Cancel` to stop. A successful `answer` queues a decision, not proof that the client consumed it.
- Discard pending text and drafts on expiry. Dropping the desk closes the local sockets. The channel does not approve unanswered requests or fall back to an IP connection.

A desk lasts 15 minutes, binds to its first successfully paired client UID and supports up to eight in-flight exchanges. The timeout for an individual exchange is at most five minutes. Each original or edited body is limited to 1 MiB. Device security policy can prevent IPC between apps. No headers, destination URL, credentials, or keys are needed by the desk.
