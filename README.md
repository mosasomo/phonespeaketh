<p align="center">
  <img src="assets/logo.png" alt="PhoneSpeaketh logo" width="140">
</p>

<h1 align="center">PhoneSpeaketh</h1>

<p align="center">
  Play your computer's sound on your phone or another computer over your home network, with low delay.<br>
  Free and open source. No account and no device limit.
</p>

<p align="center">
  <a href="../../releases/latest"><b>⬇ Download the latest release</b></a>
</p>

![How it works: your computer sends its sound over the local network to phones and other PCs](docs/how-it-works.svg)

## Download

| File                | For                                                |
|---------------------|----------------------------------------------------|
| `PhoneSpeaketh.exe` | Windows 10 / 11. No installer: just run it.        |
| `PhoneSpeaketh.apk` | Android 8.0 or newer                               |

Both are on the **[Releases page](../../releases/latest)**.

- **Windows:** the app isn't code-signed, so Windows may say *"Windows protected your PC"* the first
  time. Click **More info → Run anyway**.
- **Android:** open the APK on your phone and allow *install unknown apps* if asked.

## Quick start

<img src="docs/quick-start.png" alt="Run it on the computer, open it on the phone, tap the computer to listen" width="700">

1. Run PhoneSpeaketh on the computer whose sound you want to share. On the **Server** page, choose
   a source (usually *System default*) and make sure the server is **On**.
2. Open PhoneSpeaketh on your phone or another computer on the same Wi-Fi or LAN.
3. Tap the computer under **Servers**. If it isn't listed, type the IP address shown on the
   computer's Server page.

When Windows Firewall asks, allow PhoneSpeaketh on private networks.

## Features

- Stream what you hear (any playback device) or any microphone or line input
- Opus (64–320 kbps) or uncompressed PCM, 48 kHz stereo
- Servers on your network appear automatically
- Any number of listeners at once
- Android keeps playing with the screen off
- **Mic mode:** send the sound into a virtual audio cable (e.g. VB-CABLE) so other apps can use it as a microphone
- Volume boost up to +15 dB, tray icon, launch on startup

![Pipeline: capture, encode in 5 ms frames, send over UDP, small jitter buffer, play](docs/pipeline.svg)

## Security

PhoneSpeaketh is for **trusted home networks**. There is no password: anyone on the same network can
connect to a running server and hear its sound. Turn the server off on public Wi-Fi, and don't
forward its ports to the internet.

| Port  | Protocol | Use                         |
|-------|----------|-----------------------------|
| 59110 | TCP      | Control connection          |
| 59210 | UDP      | Finding servers (broadcast) |

## Building from source

**Desktop (Windows):** needs [Rust](https://rustup.rs) 1.85 or newer.

```sh
cargo build --release
# -> target/release/phonespeaketh.exe
```

**Android:** needs a JDK and the Android SDK (platform `android-36`, build-tools `36.1.0`). No Gradle.
See [android/README.md](android/README.md).

```powershell
powershell -ExecutionPolicy Bypass -File android/build.ps1
# -> android/build/PhoneSpeaketh.apk
```

**Releases:** pushing a tag like `v0.2.0` builds both apps on GitHub Actions and publishes a release
([workflow](.github/workflows/release.yml)). First bump the version in `Cargo.toml` and in
`android/src/com/phonespeaketh/player/Protocol.java`. The workflow needs the secrets
`ANDROID_KEYSTORE_BASE64` and `ANDROID_KEYSTORE_PASSWORD`.

The code uses cross-platform libraries, but it has only been tested on Windows.

## Acknowledgements

PhoneSpeaketh was inspired by [AudioRelay](https://audiorelay.net). If it suits your needs,
please consider supporting them. They have a better app that mine. PhoneSpeaketh is an independent project and isn't affiliated
with AudioRelay.

## License

[MIT](LICENSE)
