# HarmonyOS port verification

Base commit `fa1ef9ea7`. The ARM64 debug HAP ran on a HarmonyOS 7 phone with
an unmodified Mac running Tern 1.0.2. The phone used Tern's native renderer,
terminal and chat views. The shell and both ACP agents ran on the Mac in a
disposable Git project. The first login needed the Mac's LAN address.

## What ran

| Stage | Result |
| --- | --- |
| Rust checks | Both the packaged feature set and the default features passed `cargo check` for OHOS. The macOS library check passed. The OHOS build still has unused code warnings. |
| Cross-compilation | Cargo built the Tern library for `aarch64-unknown-linux-ohos` with the SDK Clang toolchain. |
| Native linking | Rust linked `libtern.so` with undefined symbols rejected. Both libraries in the HAP were ARM64. All 21 OHOS imports from `libentry.so` resolved to Rust exports. |
| Packaging | Hvigor built the unsigned and signed debug HAPs. Both archives passed integrity checks. |
| Signing | The SDK's `hap-sign-tool.jar verify-app` verified the signed HAP. |
| Installation | A minimum SDK of 26.0.1 failed with error 9568297. HDC installed and updated the app with minimum 26.0.0 and target 26.0.1. |
| Device runtime | The phone presented the shared Tern UI through Vulkan. Scrolling and the nine-key IME worked in Settings. |
| Mac baseline | A separate loopback service with relay, STUN and port mapping off accepted two logins with a temporary SSH key. The second saw a new pane in the same window. |

On macOS, all 268 platform library tests with the camera feature passed.
The focused suites also passed. They covered transport (4), pairing,
scanning and restore (10), window recovery (4) and ACP chat (3).
`just boundary` reported zero dependency violations. Compared with the base
commit, `cargo tree` listed the same package versions and features for
ARM64 Android, iOS and macOS and x86-64 Linux, both with and without default
features. This check covered normal and build dependencies.

Headless light and dark checks covered a long
connection error at 340 × 520, host confirmation at 340 × 570 and the chat
composer with and without a keyboard. All 20 phone captures of the agent
welcome screen fit the title after the fix. Four desktop controls were
byte-identical to their baseline.

## Phone and Mac acceptance

| Scenario | Observed result |
| --- | --- |
| Scan and confirm | ScanKit read the official QR code and opened the Rust host confirmation view. The original code advertised a virtual network address. The relay and UDP attempts timed out. |
| LAN login | The test added the Mac's Wi-Fi address as an `alt` in a fresh official offer. The link went over USB to the app's pairing URI handler. Host verification, key authorization and QUIC login completed. The new Mac QR helper passed synthetic image encode/decode checks for `addr`, `alt` and duplicate addresses. Its window still needs a live scan. |
| Session discovery and terminal | The phone listed existing Mac sessions. A separate shell returned one line of `5017` for `echo $((173*29))`. Cancelling a Chinese composition left no pinyin. Selecting 你好 and submitting `echo 你好` returned one 你好 line. The Mac capture confirmed both. |
| Editing | With `xy` on the command line, backspace at the end left `x`. Moving left before backspace left `y`. The Mac confirmed both edits. A long press selected a word and dragging a handle extended the selection across three lines, including Chinese text. |
| Codex | The phone submitted a Chinese task to Codex 2.17.0 in read-only mode. A partial reply, the file tool and the edit prompt appeared. Rejecting stopped the turn and no file existed. A second request, allowed once, created only `hm-check.txt` containing `HM-5017` and a newline. The phone displayed a one-line addition in the diff and a shell tool call. |
| Antigravity | Antigravity 1.6.4 returned the requested Chinese line and `AGY-5017`. The same reply appeared on both devices. Switching back to Codex preserved its result without a repeat approval. |
| Lifecycle | Going Home and returning kept the same process and Codex transcript. A process stop and relaunch restored the pairing. After an update the session list and histories remained available. The active pane could default to the Mac's first session. |
| Network | Losing Wi-Fi broke the live connection. The Mac's remote client count fell from one to zero and returned to one while Wi-Fi was still off. The phone reopened the same Codex diff. When Wi-Fi returned, the same process reconnected again. The Mac briefly saw two clients before settling at one. |
| After reconnect | The phone sent `cat hm`, Tab and Return. The shell completed the file name and printed `HM-5017` once. Both devices showed the same output. After stopping and relaunching Tern, selecting the test terminal and Antigravity showed the same histories. |
| Signed update | Fresh signing credentials in each build initially changed the app identity. The host rejected the new device key. After pairing once under a stable signing configuration, two separately built HAPs had identical certificate chains and profiles. Installing the second kept the app identity and public key, logged in automatically and showed the existing conversations. |

## Device measurements

One ARM64 phone, API 26, Maleoon 935F. The build machine used DevEco Studio
26.0.1.450 and Native SDK 26.0.1.130 on Apple Silicon. Startup spans the
`Ability created` and `First frame presented` HiLog events. These measure app
startup through a successful Vulkan queue present, excluding launcher time
and display scanout.

| Condition | Observed |
| --- | --- |
| First Vulkan run with no pipeline cache, earlier build | 4,649 ms once. The Rust startup trace reached GPU warmup completion at 4,341 ms. |
| Relaunch after process stop, pipeline cache present | 479, 452, 460, 466 and 466 ms. Median 466 ms. Each launch had a new PID. |
| Idle on the connection page | Mean 0.53% CPU across nine valid one-second samples from ten attempts with `top`. PSS went from 409,455 to 409,356 KiB in `hidumper --mem`. |
| Connected, Codex chat idle | Mean 1.52% CPU across 16 one-second `top` samples. PSS went from 573,205 to 549,699 KiB. |
| LAN login with added address | The first successful connection answered in 582 ms, logged in at 655 ms and delivered the welcome at 665 ms. A process restart reached welcome at 665 ms. |
| Update with stable signing | First frame in 635 ms. On the new connection the first answer, login and welcome arrived at 77, 122 and 129 ms respectively. |
| Wi-Fi off and back on | The first reconnect reached welcome at 8,746 ms. The Mac sampled client count about every two seconds and saw zero clients for about 13 seconds. The next reconnect, when Wi-Fi returned, reached welcome at 854 ms. |
| Final signed build, process stopped after reconnect | The new process presented its first frame in 469 ms. Automatic login reached welcome in 567 ms without rescanning. |

Connection times start at the beginning of each attempt. Launch and network
change detection take additional time. These samples cannot establish long-term
memory or GPU stability. Input and stream latency, frame pacing, resume time
and a matched Android run remain unmeasured. The phone could still use mobile
data during the Wi-Fi test. A complete outage remains untested.

## Platform decisions

- The phone exposed OpenGL ES 3.2 but the minimum of the four storage block
  limits the renderer checks was zero. It needs three. The Vulkan backend
  loads the SDK's `VK_OHOS_surface` entry point, missing from ash 0.38.
- The [Kettu HarmonyOS implementation](https://github.com/KettuAI/harmonyos/tree/00f6f388dfa988540e02fcd8df4e129b9d88c2dc/entry/src/main/ets)
  informed window insets, network refresh on foreground, device-only Asset
  storage, pairing links and notification handling. The implementation here
  is independent and includes no Kettu source. ScanKit replaced the initial
  camera buffer reader after the preview stalled. Rust validates the link
  and presents the host confirmation.
- Tern uses the shared QUIC transport, TLS 1.3, host pins and Ed25519 device
  keys. The [login profile](../../app/tern/src/daemon/remote/profile.rs)
  offers `tern/2` and `tern`. Session data uses the existing remote protocol.
  Network callbacks recheck the current default route. A failed restore can
  retry on connectivity changes. A rejected credential does not auto-retry.

## Checks still open

Use the [build instructions](README.md) and a disposable project for a live
scan of the LAN helper, a complete network outage, IPv6-only operation, DNS
and certificate failure cases. Other device checks include rotation,
multi-touch, hardware keys, clipboard permissions, document and photo
imports, tablet layout and notification delivery. Local notifications need
a running app and permission. There is no background push service. File
export, embedded web views, native sharing and haptics are unavailable.
The host checks did not cover Android, iOS or desktop Linux builds.
