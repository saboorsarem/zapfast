<p align="center">
  <img src="docs/assets/images/logo.svg" alt="ZapFast logo" width="88" height="88">
</p>

<h1 align="center">ZapFast</h1>

<p align="center"><strong>WhatsApp, native and fast.</strong><br>A lightweight WhatsApp app for Linux, macOS, and Windows.</p>

<p align="center">
  <a href="https://zapfast.rocks/download/"><strong>Download</strong></a> ·
  <a href="https://zapfast.rocks/getting-started/">Getting started</a> ·
  <a href="https://zapfast.rocks/using-zapfast/">User guide</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

<p align="center">
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Built_with-Rust-00a884" alt="Built with Rust"></a>
  <a href="https://zapfast.rocks/download/"><img src="https://img.shields.io/badge/Linux_%C2%B7_macOS_%C2%B7_Windows-24292f" alt="Linux, macOS, and Windows"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-00a884" alt="MIT license"></a>
</p>

ZapFast is a WhatsApp client written in Rust with
[egui](https://www.egui.rs) and [fastframe](https://fastframe.dev), the
framework behind a family of native desktop apps. It links to your phone as a
companion device through
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust) and has no browser
engine. In our Linux test it opens in under a second and uses about 200 MB of
idle RAM, against 1.13 GB for WhatsApp Web.
[See the measurements](https://zapfast.rocks/benchmarks/).

The interface is available in English, Chinese (Simplified and Traditional),
Dutch, French, German, Indonesian, Italian, Javanese, Polish, Portuguese
(Brazil and Portugal), Russian, Spanish, Sundanese, and Turkish.

> **Fork note (`saboorsarem/zapfast`):** this fork adds a **pure-Rust Android
> client** in [`android/`](android/) — built with `egui` + `glow` and
> `whatsapp-rust` at ZapFast's pinned revision, hosted by Android's own
> `android.app.NativeActivity` (zero Java/Kotlin/Gradle code and zero `.dex`
> bytecode in the APK). See [Android (pure Rust)](#android-pure-rust) below.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshot-light.png">
  <img src="docs/screenshot.png" alt="ZapFast showing a conversation with an attachment, voice messages, reactions, a quoted reply, and a link preview">
</picture>

<details>
<summary><strong>Watch ZapFast in action</strong></summary>

https://github.com/user-attachments/assets/2bf86b54-45fc-4add-8de7-c426c3cdad9b

</details>

[Features](#your-chats-on-your-desktop) · [Install](#install) · [Link your phone](#link-your-phone) · [Help](#guides-and-help)

## Your chats, on your desktop

| Feature | What you can do |
|---|---|
| **Messages** | Send formatted text, replies, edits, reactions, forwards, pictures, files, stickers, GIFs, polls, and voice messages. |
| **Media in the chat** | Play voice messages, videos, round video messages, GIFs, and animated stickers in place. |
| **Your history** | Keep your chats in an encrypted archive on this computer, fetch older messages from your phone as you scroll, and export locally saved chat history as text or a ZIP with downloaded attachments. |
| **Several numbers** | Link more than one WhatsApp number and switch between them in one window. |
| **Desktop controls** | Use keyboard shortcuts, select and copy text across messages, and stay linked in the tray with notifications. |
| **Themes** | Choose light, dark, system appearance, or custom colours. On Omarchy, follow your desktop theme. |
| **Privacy** | Hide locked chats behind a code, or the whole window behind an app lock. Nothing goes to a server of ours. |

## Android (pure Rust)

`android/` is a standalone Cargo workspace containing the Android application
(`zapfast-android`, crate `zapfast_android`) and a pure-Rust build/verification
tool (`zapfast-android-xtask`). No `.java`, `.kt`, `.c`, `.cpp`, `.py`, `.sh`, or
Gradle files exist anywhere in the Android project, and no Gradle daemon or
build script runs. Only declarative `Cargo.toml` (TOML), YAML CI configuration,
and the Android-generated binary `AndroidManifest.xml` (markup, with
`android:hasCode="false"` and `android.app.NativeActivity` from the OS) are used.

### Architecture

- **Entry point:** `android_main(AndroidApp)` (`src/lib.rs`) runs `eframe`
  (`egui` 0.38 on OpenGL ES via `glow`) directly on `NativeActivity`.
- **Reused ZapFast code (verbatim via `#[path]` from `../src/`):**
  `i18n.rs` (all 16 compiled gettext locales), `qr.rs` (vector pairing QR
  painter), `transport.rs` (Happy Eyeballs multi-address WebSocket dialer),
  `proxy.rs` (SOCKS5 / HTTP CONNECT proxy support), `safety.rs` and `geo.rs`.
  `android/build.rs` compiles the existing `../assets/i18n/*.po` catalogs to Rust
  with `fastframe-i18n` (`polib` + `include-po`), with no gettext tools needed.
- **Protocol backend:** `src/worker.rs` runs `whatsapp-rust` (same pinned git
  revision as ZapFast desktop) on a Tokio runtime thread, linked with channel
  `Command`/`Event` bridge (`src/backend.rs`), just like ZapFast's `backend.rs`.
  Supports QR and phone-number pair-code linking, offline session persistence
  (`whatsapp-rust` `SqliteStore` statically bundled into the native `.so`),
  history sync via `HistorySyncStream`, live messages, reactions, replies,
  edits, revokes, forwards, receipts, typing and presence, pin/mute/archive/star
  sync, and image/document upload and download via WhatsApp CDN. VoIP/opus C
  codecs are excluded so no C media stack is pulled in.
- **Local archive & settings:** pure-Rust, serde-serialized stores with atomic
  file writes (`src/store.rs`, `src/settings.rs`) — no SQLCipher or OpenSSL C.
- **Touch UI (`src/ui/`):** welcome/linking screen (QR + pair code), chat list
  with search/filter chips and bottom navigation, conversation bubbles with
  inline `*bold*` / `_italic_` / `~strike~` / ```` ```mono``` ```` styling, quotes,
  reactions, reply/edit/forward/delete sheets, photo/document attachments,
  starred/archived views, app-lock PIN (PBKDF2-SHA256), live theme and language
  switching, proxy settings, and a full offline **Demo mode** with bundled
  ZapFast demo photos and simulated replies.
- **Not ported from desktop:** desktop-only `fastframe-*` shell pieces (tray,
  taskbar/dock, titlebar drag chrome, X11/Wayland portals, single-instance locks)
  and native C codec/media stacks (SQLCipher/OpenSSL, OpenH264 C++, libwebp
  animation encoder, libopus). TLS still links `ring` (standard `rustls` crypto
  provider, compiled to native machine code by `cargo-apk`'s NDK clang config).

### Build with pure-Rust orchestration

Prerequisites: Rust `1.100.1` (with `aarch64-linux-android` target),
`cargo-apk` 0.10 (`cargo install cargo-apk --version 0.10.0`), Android SDK
(`platforms;android-35`, `build-tools;35.0.0`, `ndk;27.2.12479018`), and JDK 21
(used only by Android SDK tools such as `keytool` and `apksigner`, never to
compile Java code).

```sh
# Set ANDROID_HOME (or ANDROID_HOME + ANDROID_NDK_HOME) and JAVA_HOME, then:
cargo run --manifest-path android/xtask/Cargo.toml -- test
cargo run --manifest-path android/xtask/Cargo.toml -- build --release --abi aarch64-linux-android
# Or build arm64 + arm32 + x86_64 into a single universal APK:
cargo run --manifest-path android/xtask/Cargo.toml -- build --release --all-abis --universal
```

Or invoke `cargo-apk` directly from `android/` (for `aarch64-linux-android`):

```sh
cd android
cargo apk build --target aarch64-linux-android --release
```

The pure-Rust `xtask` verifier checks each APK for binary `AndroidManifest.xml`,
expected ELF `e_machine` per ABI on `libzapfast_android.so`, and **zero** `.dex`,
`.class`, Java, Kotlin, C, C++, Python, JavaScript, or shell entries. Signed
outputs are written to `android/dist/`.

## Install

On Linux and macOS, run:

```sh
curl -fsSL https://zapfast.rocks/install | sh
```

On Linux it adds Plenty's signed package repository and installs ZapFast,
so it updates with your system; on a Mac it uses Homebrew. On Windows, run
the installer from the [Download page](https://zapfast.rocks/download/#windows).
If none of that fits, the Download page has
[every other way to install](https://zapfast.rocks/download/#if-the-installer-doesnt-work),
and [Getting started](https://zapfast.rocks/getting-started/) shows how to
build from source.

## Link your phone

1. Open ZapFast. It shows a QR code.
2. On your phone, open WhatsApp, then **Settings**, **Linked devices**,
   **Link a device**, and scan the code. Or click **Link with phone number**
   and enter the eight-character code on your phone.
3. Your recent chats arrive from the phone. Older messages follow as you
   scroll up.

The link survives restarts, and your phone does not need to stay online to
read what ZapFast has already stored. See
[Getting started](https://zapfast.rocks/getting-started/) for the full
walkthrough and [How it links](https://zapfast.rocks/how-it-links/) for the
details.

## Guides and help

The complete guide lives at **[zapfast.rocks](https://zapfast.rocks/)**.

| You want to… | Read |
|---|---|
| Know what ZapFast does and does not do yet | [What is ZapFast?](https://zapfast.rocks/what-is-zapfast/) |
| Link your phone or build from source | [Getting started](https://zapfast.rocks/getting-started/) |
| Learn messages, stickers, polls, and shortcuts | [Using ZapFast](https://zapfast.rocks/using-zapfast/) |
| Find settings, stored files, encryption, the app lock, and updates | [Settings and files](https://zapfast.rocks/settings-and-files/) |
| Make your own theme | [Making a theme](https://zapfast.rocks/themes/) |
| Understand what stays on this computer | [How it links](https://zapfast.rocks/how-it-links/) |
| Understand account risk | [Account safety](https://zapfast.rocks/what-is-zapfast/#account-safety) |
| Report a bug or propose a feature | Read [Contributing](CONTRIBUTING.md), then use the [issue forms](https://github.com/crmne/zapfast/issues/new/choose). |

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening an issue or pull
request. To look at the interface without a WhatsApp account, run:

```sh
cargo run --features demo -- --demo
```

[AGENTS.md](AGENTS.md) describes the architecture, [DEMO.md](DEMO.md) the
demo pages, screenshots, and recorded tours, and
[PACKAGING.md](PACKAGING.md) releases and packages.

Native notifications use Fastframe on Linux, macOS and Windows. ZapFast keeps
its account/chat routing, privacy settings, notification limits and sound
previews. Clicks open the announced message; reading a chat withdraws its
tracked notifications. OS permissions and notification presentation still apply.


## More native apps

**Want Spotify just as fast and native?** [Spotifast](https://spotifast.rocks)
is ZapFast's sibling. Both are built on
[fastframe](https://fastframe.dev).

## Acknowledgements

ZapFast uses [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust),
[egui](https://www.egui.rs), [fastframe](https://fastframe.dev), the
[Inter](https://rsms.me/inter/) typeface and Noto Color Emoji (OFL), and
[Lucide](https://lucide.dev) icons (ISC), also used for the chat wallpaper
doodles. The notification sounds are [Pidgin](https://pidgin.im)'s, under the
GPL-2.0 (see `assets/sounds/`).

ZapFast is an unofficial client and is not affiliated with WhatsApp or Meta.
Using an unofficial client may be against WhatsApp's terms of service and
could get an account suspended. Use it at your own risk. WhatsApp is a
trademark of WhatsApp LLC.

Licensed under the [MIT License](LICENSE).

## Star history

<a href="https://www.star-history.com/?repos=crmne%2Fzapfast&amp;type=date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=crmne/zapfast&amp;type=date&amp;theme=dark">
    <img alt="ZapFast GitHub stars over time" src="https://api.star-history.com/chart?repos=crmne/zapfast&amp;type=date">
  </picture>
</a>
