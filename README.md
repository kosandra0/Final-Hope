# FINAL-HOPE

A messenger for Windows and Android that needs no internet. It sends encrypted messages and files to nearby devices over
local Wi-Fi or Bluetooth. There is no account, no server and no phone number.

**[Website and downloads](https://kosandra0.github.io/Final-Hope/)** | [All versions](https://github.com/kosandra0/Final-Hope/releases)

## What it does

- **Private chats** with end-to-end encryption, delivery receipts and a typing indicator
- **Files** up to 100 MB over Wi-Fi, or 1 MB over Bluetooth; pause, continue and resume
- **Groups** of up to 32 people (text)
- **Emergency alerts** to all contacts at once
- **Sharing a place**, once, only when you choose to
- **Carrying messages:** a contact of both people can bring a sealed message to someone out of range, if they turn this on

## Know the limits

- It does not replace emergency services. If you can reach them, call them first.
- **The encryption has not been independently reviewed.** It uses established libraries: Olm through `vodozemac`, Noise
  through `snow`, and Ed25519. Do not stake your safety on it.
- Devices must be close: on the same Wi-Fi network, or within Bluetooth range.
- Two PCs cannot connect to each other yet. Bluetooth works between a PC and a phone only.
- A message is carried by one person at most.
- Device tests ran on one Windows 10 PC and one Redmi 9A (Android 10, 32-bit). 64-bit phones are supported but not tested yet.

## Install

| | Needs | File |
|---|---|---|
| Windows | Windows 10 or 11, 64-bit | `FINAL-HOPE_1.0.0_x64-setup.exe` |
| Android | Android 7 or newer, 32-bit or 64-bit | `FINAL-HOPE_1.0.0.apk` |

Compare the file's SHA-256 with the one on the release page before you install it. The Windows installer has no publisher
certificate, so Windows may warn about it. The Android app does not come from the Play Store, so Play Protect may offer to
scan it. Let it scan, and keep Play Protect on.

## First messages

1. Install the app on both devices and choose a name on each.
2. Join the same Wi-Fi on both (a hotspot without internet is enough) and choose **Turn on local Wi-Fi**. For a PC and a
   phone, **Turn on Bluetooth** works too.
3. The other device appears under **Connected now**. Add it, and accept the request there.
4. Write a message.

Guest Wi-Fi often keeps devices apart. If nobody appears, try another network or a phone hotspot.

## Build it yourself

You need Rust (see `rust-toolchain.toml`), Node.js and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/).
For Android you also need the Android SDK, the NDK and JDK 17.

```
cd apps/desktop
npm ci
npx tauri dev                                             # run on Windows
npx tauri build                                           # Windows installer
npx tauri android build --apk --target armv7 aarch64      # Android, unsigned
```

Tests: `cargo test --workspace`, and `npm test` in `apps/desktop`. Tests with real devices are in `apps/desktop/e2e`.

| Folder | Holds |
|---|---|
| `crates/` | The shared Rust core: identity, encryption, storage, Wi-Fi, Bluetooth, messages |
| `apps/desktop/` | The app for Windows and Android (Tauri and React) |
| `protocol/` | The message format |
| `website/` | The website |

Other people's software in the app: [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
