#!/usr/bin/env bash
set -euo pipefail
umask 077
dir="$HOME/.ohos/tern/push"
label=io.github.xxxxzb.tern.push
domain="gui/$(id -u)"
plist="$HOME/Library/LaunchAgents/$label.plist"

unload() {
    if launchctl print "$domain/$label" >/dev/null 2>&1; then
        launchctl bootout "$domain/$label"
    fi
}

case "${1:-}" in
    push-stop)
        unload
        rm -f "$plist"
        exit 0 ;;
    push-start) ;;
    *) exit 2 ;;
esac

[[ -d $dir && ! -L $dir && -O $dir && $(stat -f '%Lp' "$dir") == 700 ]] || {
    echo "Set up the private push directory first." >&2
    exit 1
}
stage=$(mktemp -d "$dir/agent.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
bun build tools/harmonyos/push.ts --target=bun --outfile="$stage/gateway.js"
plutil -create xml1 "$stage/service.plist"
plutil -insert Label -string "$label" "$stage/service.plist"
plutil -insert ProgramArguments -json '[]' "$stage/service.plist"
plutil -insert ProgramArguments.0 -string "$(command -v bun)" "$stage/service.plist"
plutil -insert ProgramArguments.1 -string "$dir/gateway.js" "$stage/service.plist"
plutil -insert WorkingDirectory -string "$dir" "$stage/service.plist"
plutil -insert KeepAlive -bool YES "$stage/service.plist"
plutil -insert ThrottleInterval -integer 30 "$stage/service.plist"
plutil -insert Umask -integer 63 "$stage/service.plist"
plutil -lint "$stage/service.plist"
mkdir -p "$(dirname "$plist")"
unload
mv "$stage/gateway.js" "$dir/gateway.js"
mv "$stage/service.plist" "$plist"
launchctl bootstrap "$domain" "$plist"
