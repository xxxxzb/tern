# Tern and Stencil on HarmonyOS

**Tern Remote** (`org.tern.remote.example`) pairs with a computer and uses
its Tern sessions. The phone runs the Rust mobile client. Scan Kit reads
the QR code and the client asks you to confirm the computer before it
connects. Native Asset stores the device key. The client requests Internet
access and network status so it can reconnect when the network returns.

**Stencil** (`org.stencil.ohos.example`) is the offline platform sample.

It opens a Stencil document with a text field and a Clear
button. An ArkTS ability supplies the window, display settings and keyboard
insets. Rust handles layout, touch and text editing, and presents frames
through Vulkan on the XComponent surface.

Both apps use the same window and input code. The sample requests no
permissions. Each app keeps copied text in memory within the app.

## Build on macOS

Install the repository's [build tools](../../README.md#building-from-source),
`jq` and DevEco Studio with the HarmonyOS 26.0.1 SDK and Native SDK. The
[build profile](project/build-profile.json5) targets 26.0.1 and accepts
26.0.0 or later. If DevEco Studio is outside `/Applications`, set
`DEVECO_HOME` to the app's `Contents` directory.

Run from the repository root with the pinned Rust toolchain.

```sh
rustup target add aarch64-unknown-linux-ohos
just check-tern-harmonyos
just tern-harmonyos
```

The first recipe checks the Rust code. The second builds an unsigned debug
HAP, verifies the ARM64 libraries and checks that the C bridge imports the
entry points Rust exports. Neither step requires a phone or a developer
account. The output is `target/harmonyos/tern-unsigned.hap`.

For the offline sample, use `just check-stencil-ohos` and `just stencil-ohos`.
The output is `target/harmonyos/stencil-ohos-unsigned.hap`.

## Run on a phone

Each build prints a fresh DevEco project directory under `target/harmonyos/`.
Open that directory in DevEco Studio, select the connected ARM64 phone,
configure local debug signing and run the entry module.
Keep signing files in the generated directory or outside the checkout.
Rebuild with the same recipe after changing Rust code. Reuse the signing
identity when updating the app so the device can still read its key.

### Pair and reconnect

1. On the computer, open **Connect from mobile** in Tern and enable remote
   access. Use its code when the phone can reach the host. For a direct
   connection over the same Wi-Fi on macOS, run `just pair-tern-harmonyos`.
   This pipes the link from `tern remote pair` into a local QR window and
   adds the Mac's Wi-Fi address on port 8376. For Ethernet, set
   `TERN_LAN_INTERFACE` to the interface name. Keep the code private.
2. Open **Tern Remote** on the phone. Scan the code and verify the computer,
   account and key before tapping **Pair**. Cancelling must leave the phone
   unpaired. A code can be read even if none of its addresses are reachable.
3. Select a disposable terminal on the computer. On the phone, enter
   `echo $((173 * 29))`. Check for one line containing `5017` on both ends.
4. Interrupt the connection. Restore the network and check that the same
   terminal and its history return. Run a different command in that terminal.
   Stop and relaunch the phone app to check that it can sign in without
   another scan.

For local automation, a debug build also takes a pairing link in the
launch Want. It goes through the same confirmation. Keep the URI out of
shell history, logs and screenshots.

### Check the offline sample

1. Open **Stencil**. Check that the text field and **Clear** fit inside
   the system bars.
2. Tap the field. Type `nihao` with a Chinese input method and select
   `你好`. The candidate should appear once. Insert a newline, press
   Backspace and check that both characters remain.
3. Rotate the phone with the keyboard open. Press Back to hide it, return
   to the home screen and reopen the sample. The text should remain while
   the process is alive, and the field should still accept input.
4. Tap **Clear** and verify the field empties. Switch system appearance
   and check that the text stays legible in both themes.

## Test on the host

After fetching the [test assets](../../README.md#building-from-source),
run the input, geometry and document tests with cargo-nextest.

```sh
cargo nextest run --locked -p stencil-platform -p stencil-ohos -E 'test(ohos_) | package(stencil-ohos)'
cargo nextest run --locked -p tern -p stencil-termview -p stencil-secrets --lib -E 'test(session::hosts::) | test(daemon::remote::pair::) | test(device::tests::) | test(view::pair::) | test(view::scan::) | package(stencil-termview) | package(stencil-secrets)'
cargo nextest run --locked -p tern --lib -E 'test(a_fresh_device_pairs_once_with_a_code_and_reconnects_without_it)'
CARGO_BIN_EXE_tern="$PWD/target/debug/tern" cargo nextest run --locked -p tern --test it -E 'test(remote::two_people_on_two_connections) | test(remote::the_devices_own_key) | test(remote::a_host_reached_by_endpoint_id_logs_in_through_the_relay_and_hears_a_restart)'
```

The host tests use temporary keys and local services. One test sends
`173` to a shell, restarts the service and sends `29`. The same shell must
return `5017` once. Use a phone to verify Scan Kit, Native Asset, network
callbacks, the keyboard and Vulkan presentation.
