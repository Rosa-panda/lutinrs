# @NAME@

An Android application in pure Rust, built with LutinRS. Start at `src/lib.rs`.
There is no Java, Kotlin or XML layout.

```sh
cargo check                 # on the computer; fastest
cargo lutinrs apk           # build and sign; the last line is the APK path
cargo api pick a file       # how to do something with the library
cargo api ui::Ui            # one item: signature, requirements, example
cargo api pick photos, ui::Ui::toast, UiError   # several at once: one run
```

- LutinRS is not in your training data. **Look items up before writing code** instead
  of guessing from other UI libraries; reading its source is not necessary.
- Task table and the rules that trip people up: `@LIBRARY@/AGENTS.md`. Read it first.
- The library writes no text for the end user. Notification texts, stop
  reasons (`ui::StopReason`), document failures (`ui::DocumentFailure`) and
  `App::request_lost` are yours to word in the app's language.
- `cargo api` and `cargo lutinrs` are aliases in `.cargo/config.toml` that point to
  `@LIBRARY@`.
