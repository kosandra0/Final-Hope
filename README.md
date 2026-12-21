<p align="center"><img src="website/media/logo.webp" alt="FINAL-HOPE logo: a shield with the letters FH and a message bubble" width="360"></p>

# FINAL-HOPE

A messenger for Windows and Android that also works without the internet. It sends encrypted messages and files to nearby
devices over Bluetooth or local Wi-Fi, and anywhere over an internet connection. There is no account and no phone number.

**[Website and downloads](https://kosandra0.github.io/Final-Hope/)** | [All versions](https://github.com/kosandra0/Final-Hope/releases)

## What it does

- **Private chats** with end-to-end encryption, delivery receipts and a typing indicator
- **Any connection:** Bluetooth, local Wi-Fi, or the internet through Wi-Fi or mobile data. You choose which are on
- **Contact codes:** exchange them once to reach someone far away
- **Files** up to 100 MB over Wi-Fi and the internet, or 1 MB over Bluetooth; pictures, voice notes, pause and resume
- **Groups** of up to 32 people, with files
- **Emergency alerts** to all contacts at once
- **Sharing a place**, once, only when you choose to
- **Carrying messages:** a contact of both people can bring a sealed message to someone out of range, if they turn this on
- **Search**, muting, and deleting old messages after a time you choose

## Know the limits

- It does not replace emergency services. If you can reach them, call them first.
- **The encryption has not been independently reviewed.** It uses established libraries: Olm through `vodozemac`, Noise
  through `snow`, and Ed25519. Do not stake your safety on it.
- Without the internet, devices must be close: on the same Wi-Fi network, or within Bluetooth range.
- Over the internet, both people must be online at the same time. Messages wait on the sender's device, not on a server.
- The internet connection uses public servers of the [iroh](https://iroh.computer) project to find and reach the other
  device. They see internet addresses, public keys and times, but no messages and no names. Contacts you connect to can
  see your internet address. Turn it off and the app uses no server at all.
- Device tests ran on one Windows 10 PC and one Redmi 9A (Android 10, 32-bit). Two phones together, two PCs together,
  real mobile data and 64-bit phones are built in, but not tested by the maker yet. Reports are welcome.

## Install

| | Needs | File |
|---|---|---|
| Windows | Windows 10 or 11, 64-bit | `FINAL-HOPE_1.4.0_x64-setup.exe` |
| Android | Android 7 or newer, 32-bit or 64-bit | `FINAL-HOPE_1.4.0.apk` |

Compare the file's SHA-256 with the one on the release page before you install it. The Windows installer has no publisher
certificate, so Windows may warn about it. The Android app does not come from the Play Store, so Play Protect may offer to
scan it. Let it scan, and keep Play Protect on.

## First messages

1. Install the app on both devices and choose a name on each.
2. Join the same Wi-Fi on both (a hotspot without internet is enough) and choose **Turn on local Wi-Fi**. In the same
   room, **Turn on Bluetooth** works too. Until Android 11, searching over Bluetooth needs the location permission and
   location turned on; the app does not read your position for it.
3. The other device appears under **Connected now**. Add it, and accept the request there.
4. Write a message.

Far apart? Choose **Turn on internet** on both, send each other **Your code** in any other app, and enter it under
**Their code**.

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
| `crates/` | The shared Rust core: identity, encryption, storage, Wi-Fi, Bluetooth, internet, messages |
| `apps/desktop/` | The app for Windows and Android (Tauri and React) |
| `protocol/` | The message format |
| `website/` | The website |

Other people's software in the app: [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
