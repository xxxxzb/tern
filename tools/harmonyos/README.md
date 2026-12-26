# Tern for HarmonyOS

The ARM64 app is a native Tern client. The Mac runs the session daemon,
shells, and ACP agents. The phone renders terminal grids with `stencil-termview`
and agent chats with `tern-surface`.

## Build a debug HAP on macOS

Install `rustup`, `just`, Bun, and DevEco Studio with the HarmonyOS SDK and Native
SDK. The [build profile](project/build-profile.json5) targets 26.0.1.
[env.sh](env.sh) defaults to `/Applications/DevEco-Studio.app/Contents`.
For another installation, set `DEVECO_HOME` to the app's `Contents` directory.

Run these commands at the repository root. No device or login is needed.

```sh
rustup target add aarch64-unknown-linux-ohos
just tern-harmonyos doctor  # check host tools, the Rust target, and Native SDK headers
just tern-harmonyos check   # cargo check for the Tern library, without linking
just tern-harmonyos         # build target/harmonyos/Tern-unsigned.hap
```

[build.sh](build.sh) loads the environment and runs Cargo with
`--locked --no-default-features`. The default action, `build`, links Rust as
`libtern.so` and stages a temporary copy of [project](project/) under
`target/harmonyos/`. Hvigor builds the C bridge, `libentry.so`, and packages
the app. The script checks the archive, both ARM64 libraries, and the
bridge's OHOS imports against Rust exports.

## Phone interactions

On launch, Tern restores the last remote pane. A notification targets its own
pane instead. A missing target opens the session list. The location file stores
numeric IDs and hashes of the host, window and workspace keys. Long-press the
launcher icon to scan a pairing code or find an approval, terminal or agent.
If HarmonyOS [restarts Tern after a crash](https://developer.huawei.com/consumer/cn/doc/HarmonyOS-references/js-apis-app-ability-apprecovery/),
the app uses that same saved location and ignores the original launch action.
It won't reopen the scanner, attach the image again or follow an old alert.

The home screen card shows task counts and the last update time. Tap the
counts for the inbox. The bottom row opens a recent agent, a terminal or
a pending approval. Before pairing, the last shortcut opens the scanner.
Approvals still require confirmation in Tern. On refresh, the card hides
counts older than 30 minutes. It stores no host names, pane IDs or messages.

Share one picture from another app and choose a connected chat. Sending is
still a separate action. Tern checks the format and limits the input to 16 MiB,
16,384 pixels per side and 16,777,216 pixels in total. A pending private copy
expires after ten minutes. The system Paste button grants access for one paste.

For a floating preview **inside Tern**, choose **Watch in corner**. To test a
system Float View, build with `TERN_OHOS_FLOAT_VIEW=1` only on an installation
path that permits [FLOAT_VIEW](https://developer.huawei.com/consumer/cn/doc/harmonyOS-guides/restricted-permissions/).
The switch includes the menu entry, permission declaration and reason. Choose
**Toggle Float View** in the foreground and grant permission on the device.
The view shows the task state and timestamp. Tap to return or use the system
close button to stop it. HDC rejected the declaration with the tested debug
profile, so the ordinary debug HAP omits it.

If the profile also permits `ohos.permission.USE_FLOAT_BALL`, run
`TERN_OHOS_FLOAT_BALL=1 just tern-harmonyos build`. This enables Float
View too. Minimizing the view shows a [floating ball](https://developer.huawei.com/consumer/cn/doc/HarmonyOS-references/js-apis-floatingball/)
with Tern's name and task state. The window can still open on its own
if the device lacks ball support or the permission check fails.

## Notification services

Local alerts work while Tern is running with notification permission.
Tern skips denied alerts and drops queued alerts when a newer update or
cancellation supersedes them. The default build sends no device token to
a gateway. These optional integrations require separate setup.

- **Push Kit** requires a provisioned app and an operator of the existing push
  service. Integrate [deliverHarmony](push-gateway.ts) after verifying the
  grant and resolving the device. Supply an authorized server-side sender,
  project and client IDs, the registered bundle and an approved category.
  Keep provider credentials on that server. Compile with
  `TERN_OHOS_PUSH_GATEWAY` set to the gateway's HTTPS origin without a trailing
  slash and configure the same `push_gateway` in Tern. The client checks both
  values before registering. The adapter alone does not run a service.
- **Live View** requires an approved event type. Build with
  `STENCIL_OHOS_LIVE_EVENT` set to that type. Ordinary notification handling
  remains available without it.

Run `bun test --isolate ./tools/harmonyos/*.test.ts` for the ArkTS service
tests. They simulate the kit callbacks. Repeat permission, delivery and
launcher tests on a device for every signing or provisioning change.

## Sign, install, and read logs

For initial signing or installation, connect exactly one device and authorize
USB debugging on it. For initial signing, put `devecocli` on your `PATH` and
run `devecocli auth login`. Once the signing profile is saved locally, the
`sign` command can build and verify an update with the phone disconnected.
Both commands rebuild the app, sign it, verify the signature, and write
`target/harmonyos/Tern-signed.hap`. Choose one.

- `just tern-harmonyos sign` stops after writing the signed HAP.
- `just tern-harmonyos install` also installs or updates `io.github.xxxxzb.tern`
  with `hdc install -r` and starts `EntryAbility`.

The first signed build runs `devecocli signature generate` in the temporary
project. [sign.ts](sign.ts) saves the CLI's signing settings, including
encrypted passwords, in `~/.ohos/tern/signing.json` with mode 0600. Keep this
file and the referenced files in `~/.ohos/config/` private. Later builds
apply the same identity to a fresh copy of the project. Verification extracts
the certificate chain and profile in the staging directory, removed on exit.

Changing the debug signing identity can prevent the app from reading the
device key saved by the previous build. If a certificate expires or the
profile does not include your phone, back up the local settings and signing
material before renewing them. Moving `signing.json` aside makes the next
signed build request a new configuration. You may need to pair again and
remove the old device authorization on the Mac.

Run `just tern-harmonyos logs` to follow the `Tern`, `Picker`, and
`Notifications` tags in HiLog. `First frame presented` marks the first
successful Vulkan queue present. `Native startup failed` means the app reported an
error before it entered the event loop.

## Connect to an official Mac host

1. Put the Mac and phone on the same LAN. In Mac Tern 1.0.2, press
   **Control–Command–H** to open the host switcher. Leave the search empty.
   Choose **Connect from mobile…** (从移动设备连接…) below **Add remote host…**.
   The Tern menu bar icon also offers this command.
2. Choose **Scan the code** (扫描二维码) on the phone. HarmonyOS opens the
   system scanner. It returns a pairing link to Tern for validation.
3. Check the computer, account and host key before confirming. If the code
   expired, request a new one on the Mac. Never share the link or QR code.

Tern uses the existing remote service and discovery paths. A shared Wi-Fi
network alone does not prove that QUIC has a direct path to the host.

### When only the Mac's virtual network is in the code

If the phone times out while the Mac advertises a VPN address, leave mobile
access enabled on the Mac and run `just tern-harmonyos pair` on it. This
requires the official `tern` CLI and `xcrun swift`. Scan the code in the
Mac dialog, check the host key on the phone, and close the dialog. The
one-time code expires after ten minutes. Keep it out of screenshots.

The helper pipes `tern remote pair` into [pair.swift](pair.swift) and
includes the Mac's Wi-Fi IPv4 address on UDP port 8376 in the existing
`addr` or `alt` field. It does not write the link to disk. For Ethernet,
set `TERN_LAN_INTERFACE` to the interface that reaches the phone. If the
Mac changes addresses and the saved routes fail, generate a new code.
The phone still needs a route to the Mac. See the [device results](STATUS.md)
for which steps were tested together.

### Test Tern over Tailscale and 5G

Keep the Mac online with Tern remote access enabled. Make sure the
`tailscale` and `tern` commands work on the Mac. The saved pairing must
include the Mac's tailnet address. The phone needs a VPN route available
to **native HarmonyOS apps**. An Android client in a container can answer
Tailscale probes even when native Tern connects over public IPv6.

1. Connect one phone via USB. Turn off Wi-Fi on the phone and check for 5G.
   Use the phone's tailnet IPv4 address in place of the example below.
2. Start the check on the Mac. Wait for `Baseline ready`, then reopen Tern
   on the phone or retry the saved host to establish a new connection.
   The default timeout is 60 seconds. Set `TERN_TAILNET_TIMEOUT` in seconds
   to change it.

   ```sh
   TERN_TAILNET_PEER=100.100.100.12 just tern-harmonyos test-5g
   ```

3. Check the terminal separately. Open a disposable Mac session, confirm a
   new line appears on the phone, type a different marker on the phone
   and verify the Mac receives it once. Close the test session afterwards.

The check requires 5G NR, a mobile data address, no Wi-Fi address and a
running Tern process. Both Tailscale byte counters must increase. The Mac
must see a new Tern login from the selected peer's tailnet IPv4 or IPv6
address. A Tern relay login or a public IPv6 login cannot pass. Tailscale
can use either a direct connection or its own relay. The check leaves the
VPN, Wi-Fi, device permissions and saved hosts unchanged.

## Follow a frame and a login

1. [EntryAbility](project/entry/src/main/ets/entryability/EntryAbility.ets)
   passes sandbox paths and a system-service callback through `libentry.so`.
   [The Rust entry point](../../app/tern/src/lib.rs) restricts the config
   directory and starts the shared `view::app::main` once per process.
2. [Index](project/entry/src/main/ets/pages/Index.ets) mounts a surface
   XComponent. [Its C callbacks](project/entry/src/main/cpp/entry.c) forward
   the native window, size changes, touches and keys to the
   [platform event loop](../../lib/platform/src/ohos/mod.rs). The loop owns
   a reference to the window until the rendering surface detaches.
3. [Native VSync](../../lib/platform/src/ohos/vsync.rs) schedules frames.
   The window driver presents the shared UI through Vulkan. The
   [input method](../../lib/platform/src/ohos/ime.rs) forwards composition,
   commits and deletions. ArkTS reports the keyboard inset, so Tern can
   resize the terminal and chat area once.
4. ScanKit and incoming pairing links both reach the
   [host confirmation view](../../app/tern/src/view/scan.rs).
   The [session manager](../../app/tern/src/session/hosts.rs) handles pairing
   and restore. The Mac authorizes the device and runs the shell and ACP agents.
   The phone uses the remote session stream to render the terminal, tool
   calls and diffs and send input and approval decisions back to the Mac.

## Merge upstream changes

- **Target selection.** Rust reports both `target_os = "linux"` and
  `target_env = "ohos"`. Use `linux_desktop` from [stencil-cfg](../../lib/cfg/src/lib.rs)
  for desktop Linux code. In Cargo manifests, use
  `cfg(all(target_os = "linux", not(target_env = "ohos")))` for its dependencies.
  After a toolchain update, add the OHOS target again for the new nightly.
- **Native dependencies.** Inspect the packaged graph with
  `cargo tree --locked -p tern --no-default-features --target aarch64-unknown-linux-ohos -e normal,build`.
  Desktop Linux initially pulled in Wayland, X11 and D-Bus. The mobile graph
  excludes those and still builds native code for ring, SQLite, Zstandard
  and Luau. Keep the SDK compiler wrappers in [env.sh](env.sh). Luau's
  Linux default requested `-lstdc++`, which the SDK linker could not find.
  The OHOS build uses the SDK's shared libc++.
- **Window and input.** ArkTS owns `EntryAbility` and the `XComponent`.
  [`tern_ohos_init`](../../app/tern/src/lib.rs) starts the shared `view::app::main`.
  Keep [tern.h](project/entry/src/main/cpp/tern.h) in sync with the
  [OHOS platform backend](../../lib/platform/src/ohos/). After changes to
  `lib/window` or `lib/gfx`, check input and surface recreation with Vulkan
  through [VK_OHOS_surface](../../lib/gfx/src/gpu/vulkan/ohos.rs).
- **Mac compatibility.** Keep pairing and QUIC transport in the shared
  [remote client](../../app/tern/src/daemon/remote/) and [stencil-net](../../lib/net/).
  After changes to [the wire schemas](../../app/tern/proto/) or session
  restore, test against an unmodified Mac release on the same LAN. Use
  **Connect from mobile…** on the Mac and **Scan the code** on the phone.
  Check terminal input, chat approvals, and reconnects in a test session.
- **Session and view changes.** Recheck [routing](../../app/tern/src/session/routes.rs)
  against the daemon's pane list and screen pull protocol. A running pane
  can keep reporting `screen_due` after its first frame. Match attachment
  eligibility, AccessKit actions and keyboard resizing to their shared views.

See [verification results and remaining checks](STATUS.md).
