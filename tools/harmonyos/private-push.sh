#!/usr/bin/env bash
set -euo pipefail
umask 077
dir="$HOME/.ohos/tern/push"
mkdir -p "$dir"
cd "$dir"
ip=$(tailscale ip -4)
bun -e '
    import { isIPv4 } from "node:net";
    const ip = process.argv[1];
    const [a,b] = ip.split(".").map(Number);
    if (!isIPv4(ip) || a !== 100 || b < 64 || b > 127) throw Error("Expected a Tailscale IPv4 address");
' "$ip"
for file in ca.crt server.crt server.key; do
    if [[ -e $file || -L $file ]]; then
        echo "A private gateway certificate already exists. Back it up before replacing it." >&2
        exit 1
    fi
done
stage=$(mktemp -d ./setup.XXXXXXXX)
trap 'rm -rf "$stage"' EXIT
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 730 \
    -subj '/CN=Tern private gateway CA' -keyout "$stage/ca.key" -out "$stage/ca.crt" \
    -addext 'basicConstraints=critical,CA:TRUE,pathlen:0' -addext 'keyUsage=critical,keyCertSign'
openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
    -subj '/CN=Tern private gateway' -keyout "$stage/server.key" -out "$stage/server.csr"
printf 'subjectAltName=IP:%s\nbasicConstraints=critical,CA:FALSE\nextendedKeyUsage=serverAuth\n' "$ip" >"$stage/server.ext"
openssl x509 -req -in "$stage/server.csr" -CA "$stage/ca.crt" -CAkey "$stage/ca.key" \
    -CAcreateserial -days 365 -extfile "$stage/server.ext" -out "$stage/server.crt"
openssl verify -CAfile "$stage/ca.crt" -verify_ip "$ip" "$stage/server.crt"
mv "$stage"/{server.key,server.crt,ca.crt} .
