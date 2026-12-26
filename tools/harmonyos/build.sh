#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
action=${1-build}
variant_mode=${2-}

fail() {
    echo "$*" >&2
    exit 1
}

if (( $# > 1 )); then
    [[ $# == 2 && ( $variant_mode == --release || $variant_mode == --release-compressed ) ]] ||
        fail "Use build, sign or install with --release or --release-compressed."
    case "$action" in
        build|sign|install) ;;
        check) [[ $variant_mode == --release ]] || fail "Use check [--release]." ;;
        *) fail "$action does not accept a build mode." ;;
    esac
fi

source tools/harmonyos/env.sh

out="$PWD/target/harmonyos"
sign="$PWD/tools/harmonyos/sign.ts"
sdk="$DEVECO_SDK_HOME/default/openharmony"
rust=(--locked -p tern --lib --no-default-features --target "$target")
bundle=io.github.xxxxzb.tern
mode=debug
profile=debug
link=-Wl,-z,defs,-soname,libtern.so
if [[ -n $variant_mode ]]; then
    mode=release
    profile=ci
    out="$out/${variant_mode#--}"
    link+=,--pack-dyn-relocs=relr
    rust+=(--profile "$profile" --config 'profile.ci.debug=false'
           --config 'profile.ci.opt-level="s"' --config 'profile.ci.package."*".opt-level="s"')
fi

device() {
    local id
    id=$(hdc list targets | awk 'NF && !/Empty/ {print $1}')
    [[ -n $id && $id != *$'\n'* ]] || fail "Connect one authorized HarmonyOS device."
    [[ $(hdc -t "$id" shell echo ready | tr -d '\r\n') == ready ]] || fail "Authorize USB debugging on the phone."
    hdc_args=(-t "$id")
}

case "$action" in
    push) exec bun tools/harmonyos/push.ts ;;
    push-setup) exec bash tools/harmonyos/private-push.sh ;;
    push-start|push-stop) exec bash tools/harmonyos/push-service.sh "$action" ;;
esac

if [[ ${TERN_OHOS_PRIVATE_PUSH:-0} == 1 ]]; then
    private="$HOME/.ohos/tern/push"
    ip=$(tailscale ip -4)
    openssl verify -CAfile "$private/ca.crt" -verify_ip "$ip" "$private/server.crt" >/dev/null ||
        fail "Run just tern-harmonyos push-setup on the Mac hosting Tern."
    TERN_OHOS_LOCAL_HOST_KEY=$(tern remote host-key --user | bun -e '
        const {fingerprint} = await Bun.stdin.json();
        if (!/^SHA256:[A-Za-z0-9+/]{43}$/.test(fingerprint)) process.exit(1);
        console.log(fingerprint);
    ')
    TERN_OHOS_LOCAL_CA=$(cat "$private/ca.crt")
    export TERN_OHOS_LOCAL_HOST_KEY TERN_OHOS_LOCAL_CA
    export TERN_OHOS_PUSH_GATEWAY="https://$ip:8443"
fi

case "$action" in
    pair)
        command -v tern >/dev/null || fail "Install Tern for macOS first."
        interface=${TERN_LAN_INTERFACE:-$(networksetup -listallhardwareports | awk '/^Hardware Port: Wi-Fi$/ {getline; print $2}')}
        [[ -n $interface ]] || fail "Set TERN_LAN_INTERFACE to the Mac's LAN interface."
        ip=$(ipconfig getifaddr "$interface") || fail "No IPv4 address on $interface."
        tern remote pair | xcrun swift tools/harmonyos/pair.swift "$ip"
        exit 0 ;;
    doctor)
        for tool in rustc rustup cargo bun ohpm hvigorw hdc java rsync unzip "$CC_aarch64_unknown_linux_ohos" "$llvm/llvm-readelf"; do
            command -v "$tool" >/dev/null || fail "Missing $tool"
        done
        rustup target list --installed | grep -Fx "$target" || fail "Run rustup target add $target"
        test -f "$OHOS_NDK_HOME/sysroot/usr/include/ace/xcomponent/native_interface_xcomponent.h" || fail "Missing Native SDK"
        "$CC_aarch64_unknown_linux_ohos" --version
        hdc -v
        if ! command -v devecocli >/dev/null; then
            echo 'Install devecocli for automatic signing.'
        fi
        echo "Host ready. Connect a device for initial signing or installation."
        exit 0 ;;
    check) exec cargo check "${rust[@]}" ;;
    test-5g)
        for tool in bun tern tailscale; do
            command -v "$tool" >/dev/null || fail "Missing $tool"
        done
        device
        exec bun tools/harmonyos/tailnet.ts "${hdc_args[1]}" ;;
    logs)
        device
        exec hdc "${hdc_args[@]}" shell hilog -T Tern,Picker,Notifications ;;
    build|sign|install) ;;
    *) fail "Use doctor, check, build, sign, install, pair, push-setup, push, push-start, push-stop, test-5g or logs." ;;
esac

variant=
if [[ ${TERN_OHOS_FLOAT_BALL:-0} == 1 ]]; then
    export TERN_OHOS_FLOAT_VIEW=1
    variant=-ball
elif [[ ${TERN_OHOS_FLOAT_VIEW:-0} == 1 ]]; then
    variant=-float
fi
config="$HOME/.ohos/tern/signing$variant.json"
if [[ $action != build && ! -f $config ]]; then
    command -v devecocli >/dev/null || fail "Install devecocli and run devecocli auth login."
    device
elif [[ $action == install ]]; then
    device
fi
cargo rustc "${rust[@]}" --crate-type cdylib -- -C link-arg="$link"
umask 077
mkdir -p "$out"
export LC_ALL=C
stage=$(mktemp -d "$out/stage.XXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/Tern"
rsync -a --exclude .gitignore tools/harmonyos/project/ "$app/"
if [[ $variant_mode == --release-compressed ]]; then
    bun -e '
        const file = Bun.file(process.argv[1]);
        const config = await file.json();
        config.properties = { ...config.properties, "ohos.pack.compressLevel": "ultimate" };
        await Bun.write(file, JSON.stringify(config));
    ' "$app/hvigor/hvigor-config.json5"
fi
if [[ ${TERN_OHOS_FLOAT_VIEW:-0} == 1 ]]; then
    bun -e '
        const manifest = Bun.file(process.argv[1]);
        const hap = await manifest.json();
        hap.module.requestPermissions.push({
            name: "ohos.permission.FLOAT_VIEW",
            reason: "$string:float_reason",
            usedScene: { abilities: [hap.module.mainElement], when: "inuse" }
        });
        if (Bun.env.TERN_OHOS_FLOAT_BALL === "1") {
            hap.module.requestPermissions.push({ name: "ohos.permission.USE_FLOAT_BALL" });
        }
        await Bun.write(manifest, JSON.stringify(hap));
    ' "$app/entry/src/main/module.json5"
fi
mkdir -p "$app/entry/src/main/resources/rawfile"
cp LICENSE THIRD-PARTY-NOTICES.txt "$app/entry/src/main/resources/rawfile/"
mkdir -p "$app/AppScope/resources/base/media"
cp app/tern/assets/icon/web/icon-maskable-512.png "$app/AppScope/resources/base/media/tern.png"
libs="$app/entry/libs/arm64-v8a"
mkdir -p "$libs"
"$llvm/llvm-strip" --strip-unneeded -o "$libs/libtern.so" "target/$target/$profile/libtern.so"
if "$llvm/llvm-readelf" -d "$libs/libtern.so" | grep -F 'libc++_shared.so' >/dev/null; then
    cp "$OHOS_NDK_HOME/llvm/lib/aarch64-linux-ohos/libc++_shared.so" "$libs/"
fi

cd "$app"
ohpm install
suffix=unsigned
if [[ $action != build ]]; then
    bun "$sign" "$config"
    suffix=signed
fi
hvigorw --mode module -p product=default -p module=entry@default -p buildMode="$mode" assembleHap --no-daemon
hap="$app/entry/build/default/outputs/default/entry-default-$suffix.hap"
test -s "$hap" || fail "No $suffix HAP produced."
unzip -tq "$hap"
for lib in libentry.so libtern.so; do
    unzip -p "$hap" "libs/arm64-v8a/$lib" > "$out/$lib"
    "$llvm/llvm-readelf" -h "$out/$lib" | grep -F 'AArch64' >/dev/null || fail "Expected ARM64 $lib"
done
"$llvm/llvm-nm" -D --undefined-only "$out/libentry.so" | awk '/ (stencil|tern)_ohos_/ { print $NF }' | sort -u > "$out/imports"
"$llvm/llvm-nm" -D --defined-only "$out/libtern.so" | awk '/ (stencil|tern)_ohos_/ { print $NF }' | sort -u > "$out/exports"
grep -Fx tern_ohos_init "$out/imports" >/dev/null || fail "Missing Rust entry point"
missing=$(comm -23 "$out/imports" "$out/exports")
[[ -z $missing ]] || fail "Missing Rust exports $missing"
if [[ $action != build ]]; then
    java -jar "$sdk/toolchains/lib/hap-sign-tool.jar" verify-app -inFile "$hap" \
        -outCertChain "$stage/debug.cer" -outProfile "$stage/debug.p7b"
    if [[ -n $variant || -n ${TERN_OHOS_PUSH_GATEWAY:-} ]]; then
        openssl smime -verify -noverify -inform DER -in "$stage/debug.p7b" -out "$stage/profile.json"
        bun "$(dirname "$sign")/check-profile.ts" "$stage/profile.json"
    fi
    if [[ -f "$stage/pending-signing.json" ]]; then
        bun -e '
            const [pending, config] = process.argv.slice(1);
            require("node:fs").copyFileSync(pending, config, require("node:fs").constants.COPYFILE_EXCL);
        ' "$stage/pending-signing.json" "$config"
    fi
fi
cp "$hap" "$out/Tern$variant-$suffix.hap"
echo "$out/Tern$variant-$suffix.hap"
if [[ $action == install ]]; then
    hdc "${hdc_args[@]}" install -r "$hap" 2>&1 | tee "$out/install.log"
    grep -Fqi 'install bundle successfully' "$out/install.log" || fail "HDC did not confirm installation."
    hdc "${hdc_args[@]}" shell aa start -a EntryAbility -b "$bundle" 2>&1 | tee "$out/start.log"
    grep -Fqi 'start ability successfully' "$out/start.log" || fail "EntryAbility did not start."
fi
