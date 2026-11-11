#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
exec cargo build --release --locked --target armv7-unknown-linux-musleabihf -p kstack-kindle "$@"
