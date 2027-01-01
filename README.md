<div align="center">

# HDMI Data

**Send files from a PC to an Android phone over an HDMI cable, and let Claude Code use the phone's Internet through the same cable.**

[![Build](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/actions/workflows/build.yml/badge.svg)](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/actions/workflows/build.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**English** · [Tiếng Việt](README.vi.md)

<img src="docs/img/desktop-sending.png" width="420" alt="The Windows app sending a 300 MB file">
&nbsp;
<img src="docs/img/android-receiving.png" width="190" alt="The Android app receiving a file">

</div>

The PC turns a file into images and outputs them on an HDMI port as if it were an ordinary display. A USB capture card
feeds those images to the phone, where the Android app rebuilds the exact original file. No Wi-Fi, Internet or data
cable between the two devices.

The same cable also lets [Claude Code on the PC use the phone's network](#claude-code-over-hdmi).

This is a research project. It runs reliably on the hardware listed under [Measurements](#measurements).

## Setup

```mermaid
flowchart LR
    PC["<b>Windows PC</b><br/>HDMI Data app<br/>HDMI port on the graphics card"]
    CARD["<b>Capture card</b><br/>MS2130 or MS2130S chip"]
    PHONE["<b>Android phone</b><br/>HDMI Data app"]
    PC -- "HDMI<br/>640×480, 60 Hz" --> CARD
    CARD -- "USB through an OTG adapter<br/>raw YUYV, 36.9 MB/s" --> PHONE
    PHONE -. "power" .-> CARD
```

| Device | Requirements |
|---|---|
| PC | 64-bit Windows 10/11 with a free HDMI port on the graphics card, or on the mainboard for integrated graphics |
| Capture card | **MacroSilicon MS2130** chip (USB `345F:2130`), or 🧪 **MS2130S** (USB `345F:2132`, often sold as "4K 60Hz"), see [Compatibility](#compatibility). MS2109 cards only deliver compressed video and will not work |
| Phone | Android 10 or later, 64-bit ARM, USB OTG. No root needed |

## Installation and use

1. Download the latest version from [Releases](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/releases). The zip contains the PC app, the APK and an illustrated guide.
2. Install the APK, open the app, then grant the Camera permission and access to the USB device. Android treats the capture card as a USB camera.
3. Open the PC app, wait for **Card connected**, and drop one or more files on it.

The phone app is always ready, even in the background or with the screen off. Its settings cover the save location,
background mode, keeping the screen on, and brightness.

Both apps are in English and Vietnamese. Choose the language in each app's settings; before Android 13 the phone app
follows the system language.

The first time the PC app sees the card, it switches the card's display to 640×480 and your screens go black for a moment.
The card then stays in that mode, so this does not happen again. To return the card to its previous resolution whenever
the app closes, turn off **Keep the card ready** in the settings.

> [!IMPORTANT]
> Turn off Night light and HDR in Windows. They change colour values, and here the colours are the data. The phone app
> warns you when it detects this.

## Compatibility

**Capture cards:** the MS2130 is tested. The MS2130S is beta: it was added from public documentation and has not been tried on a real
card. It needs a version newer than 1.2.0-beta.1. Older versions send it commands that may damage its flash memory.

The app runs on any 64-bit Intel or AMD processor. What matters is the graphics that drive the HDMI port in use.

| Graphics | Sending files | Claude Code over HDMI |
|---|---|---|
| NVIDIA | ✅ Tested on RTX 5080 | ✅ Tested on RTX 5080 |
| Intel, 12th generation Core or newer, Arc | 🧪 Beta | 🧪 Beta |
| AMD Radeon, Ryzen with Radeon graphics | 🧪 Beta | 🧪 Beta |
| Older Intel, Windows on ARM, USB display adapters | 🧪 Not tried | ❌ No driver access to the DDC channel |

🧪 **Beta** means it was built from the vendor's public documentation and tested only against stand-in drivers, never on real
hardware. If you have such a PC, please send a
[hardware report](https://github.com/nguyenvancaokyfpt/hdmi-data-transfer/issues/new?template=hardware.yml), also when it
works. **Settings → Copy details** in the PC app collects what is needed. Fixes are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Claude Code over HDMI

A PC without a network connection can still use Claude Code. Requests travel to the phone inside the HDMI picture, the
phone calls the Internet over Wi-Fi or 4G/5G, and the replies **come back through that same HDMI cable**. No root or adb.

<div align="center">
<img src="docs/img/desktop-claude.png" width="460" alt="The Claude tab in the PC app: speed in both directions, round trip and a list of requests">
</div>

```mermaid
flowchart LR
    CC["Claude Code"] <-- "local HTTP<br/>127.0.0.1:8787" --> PC["PC app"]
    PC == "640×480 picture" ==> C["MS2130 card"]
    C == "USB" ==> P["Phone app"]
    P -. "writes EDID RAM<br/>about 170 bytes/s" .-> C
    C -. "DDC channel<br/>PC reads the EDID" .-> PC
    P <-- "Wi-Fi or 4G/5G" --> API["api.anthropic.com"]
```

**The return path is the EDID.** An HDMI cable includes a DDC channel that lets a PC ask a display what it is. The answer
sits in the card's RAM, and the phone can write to that RAM over USB. The chip accepts only 250 commands per second at
1 byte each, so this path is very narrow. Claude Code sends a lot and receives little, which makes it workable. The app
never writes to the card's flash memory and restores the original EDID when you turn the feature off.

**Pair once.** The devices exchange X25519 keys over the cable and both show a 6-digit code for you to compare. After
that, every request and reply is encrypted with ChaCha20-Poly1305.

1. Install [Claude Code](https://code.claude.com) on the PC and sign in.
2. Open the **Claude** tab, turn on the switch, compare the codes and confirm on both devices.
3. Click **Open Claude Code…** and choose a working folder.

The phone shows the connection state, the number of requests and the data used. In its settings you can block network
access, or limit it to Wi-Fi or mobile data. Files can be sent while Claude is working.

> [!NOTE]
> - The PC needs a supported graphics driver, because the app reads the DDC channel through it. See [Compatibility](#compatibility).
> - Only Claude Code's API calls go over HDMI. Signing in, fetching web pages, MCP servers and terminal commands still use the PC's own network.
> - claude.ai connectors are turned off in this window, because Claude Code would contact Anthropic directly to load them.
> - `/usage` cannot show your limits in this window, because Claude Code would ask Anthropic for them directly. The **Claude** tab shows the 5-hour and 7-day limits instead, after the first reply. This needs the same version of the phone app.
> - Long replies are slow: about 170 compressed bytes per second.
> - The phone decrypts requests in order to call the API, so pair only with a phone you own.

## How file transfer works

```mermaid
flowchart TB
    subgraph S["PC: send"]
        F[File] --> H["SHA-256 of the file"]
        F --> R["RaptorQ<br/>endless packet stream"]
        R --> C["2048-byte packet<br/>id + CRC32 + 2040 data bytes"]
        H --> I["Info packet<br/>name, size, SHA-256"]
        C --> K["640×480 frame<br/>1 info packet + 299 data packets"]
        I --> K
        K --> G["OpenGL<br/>frames in step with 60 Hz"]
    end
    subgraph M["MS2130 card, transparent mode"]
        T["G channel → byte 1<br/>R channel → byte 2"]
    end
    subgraph P["Phone: receive"]
        U["Direct USB access<br/>no driver needed"] --> V["CRC check per packet<br/>drop damaged ones"]
        V --> D["Enough packets, any packets<br/>→ RaptorQ decode"]
        D --> E["Compare SHA-256"] --> O[Save file]
    end
    G -- HDMI --> T -- USB --> U
```

**Every pixel carries 2 exact bytes.** Capture cards normally compress the picture or adjust its colours, which corrupts
data. The MS2130 has a transparent mode, enabled through a few registers, that returns the exact value of each pixel.
At 640×480 HDMI uses the full 0–255 colour range, and 60 frames per second just fits USB 2.0 bandwidth.

**Lost packets are never resent.** The HDMI picture only goes one way, and the EDID return path is too slow and
depends on the graphics driver. Instead the PC sends a RaptorQ fountain code (RFC 6330): once the phone has *enough*
packets it can rebuild the file, no matter which ones went missing. The overhead is usually below 0.1%.

**Three layers of checks.** CRC32 rejects damaged packets, RaptorQ makes up for lost ones, and SHA-256 verifies the whole
file before it is saved.

### One transfer

```mermaid
sequenceDiagram
    actor U as User
    participant PC as PC app
    participant C as MS2130 card
    participant A as Phone app
    A->>C: Open the YUYV stream, enable transparent mode
    PC->>C: Switch the card's display to 640×480
    Note over C,A: The card locks on again, about 5 seconds (first time only)
    U->>PC: Drop a file
    loop 60 frames per second
        PC->>C: Frame (610 KB of data)
        C->>A: Raw pixels over USB
        A->>A: Check CRC, collect packets
    end
    A->>A: Rebuild the file, compare SHA-256, save
    A-->>U: File received
    Note over PC: Sends 10% and 2 seconds extra, then stops
```

### Frame format

A raw frame is 614,400 bytes, divided into 300 consecutive packets. Pixel *i* carries byte *2i* in its G channel and
byte *2i + 1* in its R channel.

| Position in packet | Content |
|---|---|
| 0–3 | RaptorQ packet id (block, ESI). The info packet uses `FFFFFFFF` |
| 4–7 | CRC32 of the id and data, mixed with the file's id |
| 8–2047 | 2040 data bytes |

Details are in [`crates/core/src/frame.rs`](crates/core/src/frame.rs).

## Measurements

Taken on 29 December 2026 with an RTX 5080, a Waveshare HDMI to USB card (MS2130) and a Galaxy Note 8 running LineageOS
(Android 14) over USB 2.0. Every received file matched the original's SHA-256.

| Test | Result |
|---|---|
| Raw pixels for 4 seconds | 60 frames/s, 36.9 MB/s, reference frame identical byte for byte |
| 150 MB file | 4.5 seconds, 33 MB/s, no damaged packets |
| Three files in a row, largest 500 MB, phone locked | All three received |
| 300 MB file while Claude Code was working | 13.6 seconds, 22 MB/s, no damaged packets |
| Short Claude Code question with 114 KB of context | 12 to 14 seconds |
| Phone app killed while Claude was replying, then reopened | Reconnected by itself, full reply after 53 seconds |

The first version of this project used compressed MJPEG video at 1 bit per pixel and reached 6 MB/s on the same devices.

## Project structure

```
crates/
  core/        Frame format, RaptorQ, file assembly. Shared by both apps
  link/        Two-way link for Claude: pairing, encryption, packets in both directions
  receiver/    Reads the card over USB, JNI bridge for Android
apps/
  desktop/     Windows app (Rust, gpui-kit)
  android/     Android app (Kotlin, Jetpack Compose)
docs/          User guides and images
scripts/       Release packaging
```

## Building

You need [rustup](https://rustup.rs) (the Rust version is picked up from `rust-toolchain.toml`). The Android app also
needs JDK 21, Android SDK 37.1, NDK 29.0.14206865 and `cargo install cargo-ndk`.

```powershell
cargo test -p hdmi-data-core -p hdmi-data-link   # frame format, fountain code and two-way link
cargo build --release -p hdmi-data               # Windows app
cd apps/android; ./gradlew assembleRelease       # APK
cd ../..; ./scripts/package.ps1                  # zip file in dist/
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for code conventions and translations.

### Releasing

GitHub Actions tests and builds both apps on every push. To publish a release, update `version` in `Cargo.toml` and
[CHANGELOG.md](CHANGELOG.md), then push a matching tag. The zip, exe and APK are attached to the release automatically:

```powershell
git tag v1.2.0
git push origin v1.2.0
```

The APK must always be signed with the same key, or users cannot update over an older version. Add these repository
secrets: `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`. A release stops if they are missing.

## Limitations

- When sending files, the PC cannot tell whether the phone has finished. Check the result on the phone.
- Files are limited to 1 GB because the app keeps them in RAM while receiving. Tested up to 500 MB.
- Files are not encrypted: anyone who captures the HDMI signal can read them.
- The phone powers the card, so its battery drains quickly. For long sessions use an OTG hub with a charging port.

## Credits

- [hsdaoh](https://github.com/steve-m/hsdaoh) by Steve Markgraf discovered the registers for the transparent mode of the MS2130 and MS2130S. This project has its own implementation based on that information.
- [libre213x](https://github.com/libre213x/libre213x) and [open-ms213x](https://github.com/columna1/open-ms213x) document how the MS2130S differs from the MS2130.
- [raptorq](https://github.com/cberner/raptorq), [gpui-kit](https://github.com/longbridge/gpui-kit), Jetpack Compose.

## License

[MIT](LICENSE)
