#!/bin/sh
set -eu

app=/mnt/us/kstack
tile=/mnt/us/documents/kstack.sh
[ ! -d /tmp/kstack-reader ] || { echo "Exit kstack before you uninstall the package."; exit 1; }
if [ -f "$tile" ] && cmp -s kstack.sh "$tile"; then
    rm "$tile"
fi
rm -f "$app/kstack" "$app/launch.sh"
if [ "${1:-}" != upgrade ]; then
    rm -f /var/local/kstack/cookies.json /var/local/kstack/cookies.json.tmp
fi
