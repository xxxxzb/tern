# HarmonyOS port verification

Base commit `fa1ef9ea7`. The ARM64 debug build runs the Tern UI on a HarmonyOS 7
phone. A phone-to-Mac login and the remote workflows below still need a device
owner to confirm pairing. The tests on macOS do not establish that connection.

## What ran

| Stage | Result |
| --- | --- |
| Rust checks | Both the packaged feature set and the default features passed `cargo check` for OHOS. The macOS library check passed. The OHOS build still has unused code warnings. |
| Native build | Rust linked `libtern.so` with undefined symbols rejected. The HAP contains ARM64 libraries and all 22 OHOS imports from `libentry.so` resolve to Rust exports. |
| Packaging | Both unsigned and signed debug HAPs built. The signature verifier passed. A minimum SDK of 26.0.1 failed to install with error 9568297. The phone accepted 26.0.0 with target 26.0.1. |
| Device | HDC installed and updated the app. The phone displayed the shared connection page, settings and keyboard. Both connection actions fit the short display. |
| Interaction | Scrolling worked. The system nine-key IME committed 主机 once in Settings search. Cancelling another composition left the text intact. After a background and foreground cycle the same process retained its scroll position. |
| Mac | Official Tern 1.0.2 ran a shell that returned 5017. An isolated loopback service with relay, STUN and port mapping off accepted two logins with a temporary SSH key. The second saw a new pane in the same window. |

All 270 platform library tests with the camera feature passed on macOS,
including touch, composition and camera frame conversion. The selected four
transport, five pairing and session recovery, four window recovery and three
ACP chat tests also passed. Headless checks at 340 × 520 covered both
appearances. The Vulkan path ran on the phone.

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

This short sample cannot establish long-term memory stability. Connection time,
input and stream latency, frame pacing, resume time and a matched Android run
remain unmeasured.

## Platform decisions

- The phone exposed OpenGL ES 3.2 but the minimum of the four storage block
  limits the renderer checks was zero. It needs three. The Vulkan backend
  loads the SDK's `VK_OHOS_surface` entry point, missing from ash 0.38.
- The [Kettu HarmonyOS implementation](https://github.com/KettuAI/harmonyos/tree/00f6f388dfa988540e02fcd8df4e129b9d88c2dc/entry/src/main/ets)
  informed window insets, network refresh on foreground, device-only Asset
  storage, pairing links and notification handling. The implementation here
  is independent and includes no Kettu source. Tern keeps its Rust views,
  camera decoder and host confirmation flow.
- Tern uses the shared QUIC transport, TLS 1.3, host pins and Ed25519 device
  keys. The [login profile](../../app/tern/src/daemon/remote/profile.rs)
  offers `tern/2` and `tern`. Session data uses the existing remote protocol.
  Network callbacks recheck the current default route. A failed restore can
  retry on connectivity changes. A rejected credential does not auto-retry.

## Checks still open

Use the [build instructions](README.md) and a disposable project. Pair with an
unmodified Mac on the same LAN. Check session discovery, terminal commands,
Chinese input, Codex and Antigravity, streams, tool calls, diffs, approval and
denial. Switch sessions, return from the background, interrupt the network,
then restart the process. Check that the same authorized session returns.
Keep pairing links, project data and credentials out of logs and screenshots.

Other device checks include IPv4 and IPv6 paths, DNS and certificate handling,
rotation, hardware keys, selection and paste, camera access, pickers, and
notifications. Local notifications need a running app and permission. There
is no background push service. The app imports documents and photos. File
export, embedded web views, native sharing and haptics are unavailable.
