#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
out=${1:-out/kindle.png}
host=${2:-root@192.168.15.244}
key=${KSTACK_SSH_KEY:-"$HOME/.ssh/id_ed25519_kstack"}
mkdir -p "$(dirname "$out")"
ssh -o BatchMode=yes -o IdentitiesOnly=yes -i "$key" "$host" '
set -eu
test -s /tmp/kstack-reader/pid
rm -f /mnt/us/kstack/shot.png
kill -USR1 "$(cat /tmp/kstack-reader/pid)"
count=0
until [ -s /mnt/us/kstack/shot.png ]; do
    [ "$count" -lt 80 ]
    usleep 50000
    count=$((count + 1))
done'
scp -O -q -o BatchMode=yes -o IdentitiesOnly=yes -i "$key" "$host:/mnt/us/kstack/shot.png" "$out"
