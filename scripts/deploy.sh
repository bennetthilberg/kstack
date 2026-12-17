#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
host=${1:-root@192.168.15.244}
key=${KSTACK_SSH_KEY:-"$HOME/.ssh/id_ed25519_kstack"}
ssh_cmd() { ssh -o BatchMode=yes -o IdentitiesOnly=yes -i "$key" "$host" "$@"; }
scp_cmd() { scp -O -q -o BatchMode=yes -o IdentitiesOnly=yes -i "$key" "$@"; }

scripts/build.sh --bin kstack
ssh_cmd 'test ! -d /tmp/kstack-reader && mkdir -p /mnt/us/kstack/fixtures'
scp_cmd target/armv7-unknown-linux-musleabihf/release/kstack "$host:/mnt/us/kstack/kstack.new"
scp_cmd package/launch.sh package/reader-test.sh "$host:/mnt/us/kstack/"
ssh_cmd 'set -eu
cd /mnt/us/kstack
chmod +x kstack.new
mv kstack.new kstack
tile=/mnt/us/documents/kstack-reader-test.sh
if [ -e "$tile" ]; then cmp -s reader-test.sh "$tile"; else cp reader-test.sh "$tile"; fi'

# The dictionary is big and rarely changes, so copy it only when the Kindle's
# copy is missing or a different size.
if [ -f out/dictionary.kdict ]; then
    size=$(wc -c < out/dictionary.kdict | tr -d ' ')
    there=$(ssh_cmd 'f=/mnt/us/kstack/dictionary.kdict; if [ -f "$f" ]; then wc -c <"$f"; else echo 0; fi' | tr -d ' ')
    if [ "$size" != "$there" ]; then
        scp_cmd out/dictionary.kdict "$host:/mnt/us/kstack/dictionary.kdict.new"
        ssh_cmd 'mv /mnt/us/kstack/dictionary.kdict.new /mnt/us/kstack/dictionary.kdict'
    fi
fi
