#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
scripts/build.sh --bin kstack
build=$(mktemp -d "${TMPDIR:-/tmp}/kstack-package.XXXXXX")
trap 'rm -rf "$build"' EXIT HUP INT TERM

helper=${KPM_HELPER:-"$build/kpm-helper.py"}
if [ -z "${KPM_HELPER:-}" ]; then
    revision=4800e09412ceee6cc85ca924dc13fb27ba867d9b
    curl -fsSL "https://raw.githubusercontent.com/KindleModding/KPM/$revision/kpm-helper.py" -o "$helper"
fi

stage=$build/package
mkdir -p "$stage/payload" "$build/artifact" out
cp package/manifest.json package/install.sh package/uninstall.sh package/launch.sh package/kstack.sh "$stage/"
cp target/armv7-unknown-linux-musleabihf/release/kstack "$stage/payload/"
python3 "$helper" package pack "$stage" "$build/artifact"
set -- "$build/artifact/"*.kpkg
[ "$#" -eq 1 ] && [ -f "$1" ]
cp "$1" out/kstack.kpkg
