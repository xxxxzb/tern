# HarmonyOS port verification

## Release package size, 2026-12-26

The [release commands](README.md#build-a-smaller-hap) produced these
signed ARM64 HAPs with Float View, Floating Ball and private Push Kit
enabled. Sizes are file lengths for one final artifact per mode.

| Build | Bytes | MiB | Reduction from debug |
| --- | ---: | ---: | ---: |
| Installed debug build at `6a93899ec` | 404,237,250 | 385.51 | |
| `--release` | 231,830,171 | 221.09 | 42.65% |
| `--release-compressed` | 77,240,853 | 73.66 | 80.89% |

The packaged Rust library shrank from 397,154,960 to 226,252,008 bytes.
Compression reduced its archive entry to 74,421,964 bytes. Both release
HAPs contained identical native libraries, ArkTS bytecode and resources
after extraction. The SDK verified both signatures. The certificate chain,
profile, permissions, private gateway settings and all 31 bridge imports
and exports matched the debug build.

The release target passed `cargo check`. The default debug build and 535
host tests passed.

**On the phone.** We installed both builds from `4a1a264b9` over the existing
app with `hdc install -r`. Each of five rounds used the standard build first
and the compressed build second. Settings showed the following sizes in MB.
Startup times are medians in milliseconds with the full range in parentheses.

| Build | App | Total with data | System first frame | Tern first present |
| --- | ---: | ---: | ---: | ---: |
| Standard | 236 MB | 245–246 MB | 248 (224–284) | 407 (359–429) |
| Compressed | 307 MB | 316–317 MB | 246 (234–267) | 417 (382–426) |

We excluded one warm-up per build per round and measured three cold starts
after it, giving 15 samples per build. We stopped only Tern, checked that
its process had exited and kept the disk caches. The system column uses
[`aa start -W`](https://developer.huawei.com/consumer/cn/doc/harmonyos-Guides/aa-tool/)
`TotalTime` for cold starts. The Tern column measures from `Ability created`
to `First frame presented` in the new process. These intervals overlap.
Neither measures time to remote input.

The standard build used 71 MB less app storage in every round. The faster
build varied by round for both startup measures. Before the comparison,
the first launch after updating from debug took 4,382 ms to present Tern's
first frame in a different pane. We did not reproduce that delay.

All 40 launches including warm-ups reached the foreground and established
a new connection to the Mac without pairing again. Each group ended on the
same test terminal with identical output.

We restored the standard build and confirmed its signing identity and
236 MB app size. The Mac received the edited terminal input once. In the
command search field, Backspace changed `你好` to `你` after nine-key Pinyin
input. A controlled shell task showed **运行中** in Float View, **等待输入**
in the floating ball and **已完成** after expansion. Tapping the window
returned to the pane.

We swiped Tern out of recent apps and confirmed the phone process and Mac
connection had gone away. A second test task finished on the Mac. The phone
showed **本轮任务已完成** under **更多通知** while Tern was still closed.
Tapping it started a new process, reconnected and displayed the test pane.
This used Push Kit test delivery. We did not repeat these interaction checks
on the compressed build.

## Phone input and connection recovery, 2026-12-26

**On the phone.** On build `2aa7fe9ab`, pressing Backspace in the drawer
search field left `123` unchanged. The Chinese label for tabs wrapped onto
three lines. The update used the same signing chain and profile. HDC
installed it over the existing app. Pairing survived, and the 5G check
confirmed a new Mac login over the phone's native Tailscale connection.

After the update, one Backspace changed `123` to `12` and `你好` to `你`
after nine-key Pinyin input. All five filters fit on one line. We switched
filters, closed search and reopened the keyboard. In a disposable terminal
we typed `573`, pressed Backspace and added `9`. The Mac and phone each
displayed the resulting line once.

**On the host.** The [narrow search scenario](../../app/tern/goldens/phone-search-chinese.txt)
reproduced the wrapping. After the fix we checked the filter bounds in 18
light and dark layouts covering Simplified Chinese, Traditional Chinese,
English and German. Platform tests passed 298 cases. Another 152 Tern tests
covered host sessions, push and task status. Bun passed 85 tests.

Tests simulated a keyboard reversing direction at a different height,
network validation returning on the same default network, and a tap on a
delivered notification when Push Kit failed to start. We did not induce
those conditions on the phone. A LAN or VPN route can still work before
internet validation. A saved host retries after an unreachable handshake
when validation returns. A credential rejection still requires user action.

## HarmonyOS 7 feature review, 2026-12-26

The default HAP runs on 26.0.0 and targets 26.0.1. It requests Internet
access, network state and vibration. The table distinguishes the default
app from features that require a different profile or an external service.

| Area | What the default app does | Evidence and limits |
| --- | --- | --- |
| Session recovery | Restores the last remote pane. [EntryStage](project/entry/src/main/ets/EntryStage.ets) requests a system restart after a JS or native crash. Recovery ignores the original share, scanner, notification and shortcut requests. | Verified the stage in the HAP and simulated recovery launches. The earlier device check covered ordinary relaunch. No crash was induced. |
| Images and paste | Accepts one shared image for a chat the user chooses. The system Paste button grants access for a single action. | Tested image cache expiry, cancellation and duplicate actions on the host. Paste passed on the phone earlier. The system share panel still needs a phone check. |
| Keyboard and focus | Follows docked keyboard animation, reads focus reasons on 26.0.1 and falls back to window events on 26.0.0. Handles F13–F20 and keeps shortcut repeats out of Chinese composition. | Tested key release order and composition transitions. The system IME still owns text input. A physical keyboard and split screen remain untested. |
| Memory and scrolling | Releases hidden views under memory pressure and briefly requests a higher VSync rate during fast scrolling. | Simulated pressure and checked the frame request timeout. Actual refresh rates and energy savings are unknown. |
| Touch feedback | A long press and a copy each request one effect. Moving selection handles across rows stays quiet. Opening the attachment picker no longer vibrates. | Tests cover selection and duplicate copy feedback. Copy feedback acknowledges the request. The system gives no clipboard write receipt. |
| Accessibility | The [XComponent provider](../../lib/platform/src/ohos/a11y/) exposes the shared semantic tree. The Rust surface has no nested ArkUI tree to export. | Host tests cover semantics. Spoken labels and actions need a screen reader on the phone. |
| Launcher and task card | Four launcher shortcuts open approvals, a terminal, an agent or pairing. The card offers pairing before setup and approvals afterwards. Refresh drops cached counts after 30 minutes. Reconnecting panes wait for fresh data. | Checked shortcut targets in the HAP, card expiry and routing on the host, and card layouts in DevEco Previewer. No home screen changes were made. |
| Local notifications | Groups alerts by session. Updates and cancellations invalidate pending alerts. Denied notifications stay silent. | Saw a local banner on the phone. Tested denial, replacement, cancellation and tap targets on the host. |

**Signing and pairing.** Push Kit returned `1000900010` with an unlinked
CLI profile. DevEco issued a temporary profile with the registered app
identifier, Push Kit base service and both floating permissions. The HAP
passed SDK verification. HDC refused to update the unlinked installation
with error `9568332` because the app identity changed. With the owner's
permission, we uninstalled Tern, installed the linked HAP and paired the
phone with the Mac again. The temporary profile needs renewal.

**Float View and floating ball.** A disposable shell sent controlled task
events over OSC 7501. The window showed the running task. After we minimized
it, the system ball showed that the task needed input. Tapping the ball
expanded the window with the same state. When the task finished, tapping
the window returned to its pane and dismissed the overlay.
**Watch in corner** is a separate in-app view.

**Push Kit after exit.** The phone registered with the Mac's
[private gateway](README.md#private-push-kit-gateway-on-the-mac).
The TLS endpoint rejected a different source. The loopback endpoint
rejected device registration. In each of two trials we swiped Tern away
from recent apps and confirmed that its process had exited. We then sent
an OSC 7501 event in a test shell. The unmodified Mac host forwarded the
event through the gateway to Huawei. Both test messages appeared under
**更多通知** on the phone. Tapping the first alert opened the pane that
needed input. In the second trial, we left pane B open before exit.
Tapping **本轮任务已完成** started Tern and opened pane A, which had
finished. These trials used `testMessage: true` with the Mac awake and online.

**Live View.** Huawei acknowledged the debugging application. Approval and
test device registration are pending. Tests used simulated kit callbacks.
The installed HAP leaves the event type unset.

**Combined build checks.** macOS and packaged OHOS library checks passed.
Nextest passed 138 selected Tern tests including private grant renewal,
click routing after relaunch and Live View lifecycle. Bun passed 84
tests across 11 files. The framework boundary check found zero violations.
The isolated host check passed with Tern 1.0.2.

**Card preview.** DevEco Previewer rendered the widget bytecode and
resources from the signed HAP in light and dark modes. Both initial frames
matched the project preview. A temporary project copy supplied simulated
online, partial, offline and unpaired states. Checked Chinese in both
themes and English in light mode. The preview did not exercise launcher
taps or the system's refresh schedule.

**Checks on the Mac.** Cargo checked the macOS library and both the
packaged and default OHOS feature sets. Nextest passed 296 platform
tests, 165 selected UI and terminal tests, and 201 selected Tern tests.
Bun passed 49 service and network tests. The isolated Mac shell returned
the expected output. All 34 headless phone and tablet images matched the
previous light and dark screenshots byte for byte. The framework boundary
check found no dependency violations. The build still reports unused code
and a macOS linker warning about the size of `__eh_frame`.

**Earlier default packages.** The unsigned and signed ARM64 HAPs passed archive checks.
All 31 imports from the bridge resolved to Rust exports. The SDK verified
the signature. Both packages contained byte-identical Rust libraries
and widget bytecode. The certificate chain and profile matched the
previous installation. The phone went to sleep before the update.
The device results below apply to earlier builds.

## Tailscale over 5G, 2026-12-26

**5G terminal passed after retries.** The phone reported 5G NR and had
no Wi-Fi address. Both cold starts timed out. On the longer error page
we had to scroll to reach **Retry**. The Mac recorded a public IPv6
source for the first successful login and Tern's relay for the second.
Both logins opened the same disposable shell. Each time, a new line
from the Mac appeared on the phone. We typed digits and Return on the
phone, then verified that the result appeared once on each device.

**Tailscale did not pass with the Android client in a container.** The
Mac received a TSMP reply from the Android node. Native Tern tried the
Mac's saved Tailscale address on UDP port 8376. Neither peer byte counter
grew during the login attempts or terminal exchange. The Mac saw no
Tern login from that peer.

**Native VPN passed.** With MeshArc 2.2.1 connected and Wi-Fi off, the
[5G check](README.md#test-tern-over-tailscale-and-5g) confirmed NR, a fresh
Mac login from the phone's tailnet address and increased bytes in both
directions. A new line sent from the Mac appeared on the phone. Input
from the phone produced exactly one matching result on the Mac. The
network check and bidirectional terminal input passed again after the
switch to the linked Push Kit profile.

## Phone experience update, 2026-12-26

The following checks used a HarmonyOS 7 phone and an unmodified Mac Tern host.
The previous port report below records the earlier ACP and network tests.

| Stage | Evidence |
| --- | --- |
| Checks | macOS and OHOS library checks passed, including the packaged OHOS feature set. Rust still reports unused code. The framework boundary check found zero dependency violations. |
| Host tests | Nextest passed 294 platform tests, 110 selected UI and terminal tests and 176 selected Tern tests. Bun passed 30 checked-in service tests with simulated kit callbacks. |
| Rendering | Headless phone and tablet scenarios rendered 34 light and dark images. A simulated memory warning released two hidden views and a selected chat still accepted the picture. Tested the empty chooser separately. |
| Build and link | The SDK cross-compiled both ARM64 libraries. All 31 bridge imports resolved to Rust exports. Both HAPs passed archive checks. The signed package passed SDK verification and retained the previous certificate chain and profile. |
| Installation | An HDC replacement install with minimum 26.0.0 and target 26.0.1 preserved pairing and returned to the original shell. The package requests network access, network state and vibration. |
| Device input | After a Mac-supplied echo prefix, typing digits and Return on the phone printed one result on the Mac. The prompt stayed above the keyboard. After selecting a test number, cancelling paste left the shell unchanged. Tapping the system Paste button inserted it once without submitting. |
| Navigation | After a process stop, changing the Mac's active session did not change the phone's restored pane. Closing that pane while the app was stopped opened the list on restart. HDC launch parameters selected a regular shell and a command block, showed the inbox and returned to the list with no approvals. |
| Watch in corner | While a second test session was in front, the preview reflected new output in the first. Tapping the preview returned to the first pane. |
| Performance | In the final signed build, the first Vulkan present followed ability creation by 605 ms after an update. In a connected idle shell, 12 one-second top samples averaged 1.875% CPU after discarding the initial sample. A subsequent PSS reading was 398,387 KiB. These samples do not measure scrolling frame rate or energy use. |

**Before the ACL update.** The optional Float View variant built with a permission
reason and usage scene. A signed test with that declaration failed at HDC
installation with [9568289](https://developer.huawei.com/consumer/cn/doc/harmonyOS-guides/bm-tool/)
for `ohos.permission.FLOAT_VIEW`, before any runtime prompt. The later
profile and device results are recorded above.

Device tests still needed include the actual launcher icon and home-screen
card, receipt from the system share panel, tapping a local notification,
physical keyboard shortcuts, low-memory events, haptics and frame pacing.
The scoped UI dump only exposed the XComponent container. Test spoken
labels, editing and actions with the screen reader enabled. No device
accessibility setting or home-screen layout was changed.

## Earlier port baseline

Base commit `fa1ef9ea7`. The ARM64 debug HAP ran on a HarmonyOS 7 phone with
an unmodified Mac running Tern 1.0.2. The phone used Tern's native renderer,
terminal and chat views. The shell and both ACP agents ran on the Mac in a
disposable Git project. The first login needed the Mac's LAN address.

### What ran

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

### Device measurements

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

## Other checks still open

Use the [build instructions](README.md) and a disposable project for a live
scan of the LAN helper, a complete network outage, IPv6-only operation, DNS
and certificate failure cases. Other device checks include rotation,
multi-touch, document and photo pickers, and tablet layout. Local
notifications need a running app and permission. File export and
embedded web views remain unavailable.
The host checks did not cover Android, iOS or desktop Linux builds.
