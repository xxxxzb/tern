#!/usr/bin/env bash
set -euo pipefail
umask 077
cd "$(dirname "$0")/../.."
source tools/harmonyos/env.sh

fail() {
	echo "harmonyos: $*" >&2
	exit 1
}

for tool in cargo jq ohpm hvigorw java rsync unzip "$CC_aarch64_unknown_linux_ohos" "$ohos_llvm"/llvm-{strip,readelf,nm}; do
	command -v "$tool" >/dev/null || fail "Missing $tool. Check DEVECO_HOME and the Native SDK."
done
package=${1:-stencil-ohos}
rust=(--locked --lib --target "$ohos_target" -p "$package")
case "$package" in
stencil-ohos)
	name=stencil_ohos
	entries=(stencil_ohos_init)
	;;
tern)
	name=tern
	rust+=(--no-default-features --crate-type cdylib)
	entries=(tern_ohos_init tern_ohos_network_changed stencil_ohos_set_scanner stencil_ohos_open_url)
	;;
*) fail "Unknown HarmonyOS package: $package" ;;
esac
soname="lib$name.so"
library=$(
	cargo rustc "${rust[@]}" --message-format=json-render-diagnostics -- \
		-C "link-arg=-Wl,-z,defs,-soname,$soname" |
		jq -r --arg name "$name" --arg lib "/$soname" 'select(.reason == "compiler-artifact" and .target.name == $name)
			| .filenames[] | select(endswith($lib))'
)
[[ -s $library ]] || fail "Expected one Cargo artifact for $soname"

out="$PWD/target/harmonyos"
mkdir -p "$out"
app=$(mktemp -d "$out/project.XXXXXX")
rsync -a --exclude-from=tools/harmonyos/project/.gitignore tools/harmonyos/project/ "$app/"
if [[ $package == tern ]]; then
	rsync -a --exclude-from=tools/harmonyos/project/.gitignore tools/harmonyos/remote/ "$app/"
fi
libs="$app/entry/libs/arm64-v8a"
mkdir -p "$libs" "$app/AppScope/resources/base/media" "$app/entry/src/main/resources/rawfile"
cp app/tern/assets/icon/web/icon-192.png "$app/AppScope/resources/base/media/stencil.png"
cp LICENSE THIRD-PARTY-NOTICES.txt "$app/entry/src/main/resources/rawfile/"
"$ohos_llvm/llvm-strip" --strip-unneeded -o "$libs/$soname" "$library"
if "$ohos_llvm/llvm-readelf" -d "$libs/$soname" | grep -F 'Shared library: [libc++_shared.so]' >/dev/null; then
	cp "$OHOS_NDK_HOME/llvm/lib/aarch64-linux-ohos/libc++_shared.so" "$libs/"
fi

cd "$app"
ohpm install
hvigorw --mode module -p product=default -p module=entry@default -p buildMode=debug assembleHap --no-daemon
hap="$app/entry/build/default/outputs/default/entry-default-unsigned.hap"
[[ -s $hap ]] || fail "Missing unsigned debug HAP"
unzip -tq "$hap"

export LC_ALL=C
check=$(mktemp -d "$out/check.XXXXXX")
trap 'rm -rf "$check"' EXIT
for lib in libentry.so "$libs"/*.so; do
	lib=${lib##*/}
	unzip -p "$hap" "libs/arm64-v8a/$lib" >"$check/$lib"
	"$ohos_llvm/llvm-readelf" -h "$check/$lib" | awk '
		$1 == "Class:" { elf64 = $2 == "ELF64" }
		$1 == "Type:" { shared = $2 == "DYN" }
		$1 == "Machine:" { arm64 = $2 == "AArch64" }
		END { exit !(elf64 && shared && arm64) }
	' || fail "Expected ARM64 shared library: $lib"
done
"$ohos_llvm/llvm-readelf" -d "$check/libentry.so" | grep -F "Shared library: [$soname]" >/dev/null ||
	fail "libentry.so must link against $soname by name"

{
	printf '%s\n' "${entries[@]}"
	printf 'stencil_ohos_%s\n' config foreground insets surface_created surface_changed surface_destroyed \
		touch key window_focus keyboard keyboard_end back low_memory locale
} | sort >"$check/expected"
"$ohos_llvm/llvm-nm" -D -j --undefined-only "$check/libentry.so" | awk '/^(stencil|tern)_ohos_/' | sort >"$check/imports"
"$ohos_llvm/llvm-nm" -D -j --defined-only "$check/$soname" | awk '/^(stencil|tern)_ohos_/' | sort >"$check/exports"
diff -u "$check/expected" "$check/imports"
diff -u "$check/expected" "$check/exports"

cp "$hap" "$out/$package-unsigned.hap"
echo "Unsigned HAP: $out/$package-unsigned.hap"
echo "DevEco project: $app"
