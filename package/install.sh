#!/bin/sh
set -eu

app=/mnt/us/kstack
tile=/mnt/us/documents/kstack.sh
[ ! -d /tmp/kstack-reader ] || { echo "Exit kstack before you install the package."; exit 1; }
if [ -e "$tile" ] && ! cmp -s kstack.sh "$tile"; then
    echo "Another item already uses the kstack.sh Library name."
    exit 1
fi
mkdir -p "$app" "$app/data"
cp payload/kstack "$app/kstack.new"
chmod 755 "$app/kstack.new"
mv "$app/kstack.new" "$app/kstack"
cp launch.sh "$app/launch.sh"
cp kstack.sh "$tile"
