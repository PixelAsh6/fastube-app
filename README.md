# FasTUBE

A fast, local-first music player streaming from YouTube Music: a native Windows
desktop app in Rust and a Kotlin Android app, sharing one queue.

- Fullscreen view with syllable-synced animated lyrics; browse mode with a
  sidebar, card pages and a floating player bar
- Listen Together rooms (all listening or control only) and Connect: one
  movable speaker between your own devices
- Offline downloads, first-run setup, in-app updates
- Android: Jetpack Compose + AndroidX Media3 (lock screen, Quick Settings,
  Wear OS media controls)

Status: early development. See `progress/` notes locally (not committed).

## Build (Windows)

```
cargo build --release -p fastube-spike   # renderer spike (Phase 0)
```

Requires the MSVC Rust toolchain. Android builds arrive with Phase 5
(Gradle wrapper, no Android Studio needed).

## License

MIT. See [LICENSE](LICENSE). Third-party licences are listed in
THIRD-PARTY-NOTICES.md.
