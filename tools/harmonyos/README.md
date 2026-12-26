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

## Sign, install, and read logs

Connect exactly one device and authorize USB debugging on it. For automatic
debug signing, put `devecocli` on your `PATH` and run `devecocli auth login`.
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

## Merge upstream changes

- **Target selection.** Rust reports both `target_os = "linux"` and
  `target_env = "ohos"`. Use `linux_desktop` from [stencil-cfg](../../lib/cfg/src/lib.rs)
  for desktop Linux code. In Cargo manifests, use
  `cfg(all(target_os = "linux", not(target_env = "ohos")))` for its dependencies.
  After a toolchain update, add the OHOS target again for the new nightly.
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

See [verification results and remaining checks](STATUS.md).
