#!/bin/sh

set -u
app=/mnt/us/kstack
lock=/tmp/kstack-reader
export DISPLAY=${DISPLAY:-:0}

if [ "${1:-}" != "--detached" ]; then
    read -r launched _ </proc/uptime
    runner=
    parent=$PPID
    while [ "${parent:-1}" -gt 1 ]; do
        case "$(readlink "/proc/$parent/exe" 2>/dev/null)" in
            */sh_integration_launcher) runner=$parent; break ;;
        esac
        parent=$(awk '$1 == "PPid:" { print $2 }' "/proc/$parent/status" 2>/dev/null)
    done
    setsid sh "$0" --detached "$launched" "${1:---reader}" "$runner" </dev/null >/dev/null 2>&1 &
    exit 0
fi

if ! (umask 077 && mkdir "$lock"); then
    echo "kstack is already running."
    exit 1
fi
log=$app/kstack.log
if [ -f "$log" ] && [ "$(wc -c <"$log")" -ge 1048576 ]; then
    mv "$log" "$log.old"
fi
exec >"$log" 2>&1
state=$lock/framebuffer
child=

cleanup() {
    trap '' HUP INT TERM
    if [ -n "$child" ]; then
        kill -TERM "$child" 2>/dev/null || :
        count=0
        while kill -0 "$child" 2>/dev/null && [ "$count" -lt 20 ]; do
            usleep 50000
            count=$((count + 1))
        done
        kill -KILL "$child" 2>/dev/null || :
        wait "$child" 2>/dev/null || :
    fi
    "$app/kstack" --restore "$state" || echo "The framebuffer mode did not restore."
    lipc-set-prop com.lab126.appmgrd start app://com.lab126.booklet.home
    count=0
    while [ "$(lipc-get-prop com.lab126.appmgrd activeApp 2>/dev/null)" = com.lab126.webview ] && [ "$count" -lt 60 ]; do
        usleep 50000
        count=$((count + 1))
    done
    start statusbar >/dev/null 2>&1 || :
    xrefresh || :
    echo "Stock app: $(lipc-get-prop com.lab126.appmgrd activeApp)"
    rm -f "$state" "$lock/pid" "$lock/launcher"
    rmdir "$lock"
}
trap cleanup EXIT
trap 'exit 143' HUP INT TERM
printf '%s\n' "$$" >"$lock/launcher"

runner=${4:-}
seen_runner=
if [ -z "$runner" ]; then
    lipc-set-prop com.lab126.appmgrd start app://com.lab126.booklet.home || exit 1
fi
count=0
while [ "$count" -lt 90 ]; do
    active=$(lipc-get-prop -sq com.lab126.appmgrd activeApp 2>/dev/null)
    case "$active" in
        tech.hackerdude.shell_integration.launcher) seen_runner=1 ;;
        com.lab126.KPPMainApp|com.lab126.booklet.home)
            # The runner can report Home before its own launch is active.
            # Wait for its return to Home, not for the Home we started from.
            if [ -z "$runner" ] || [ -n "$seen_runner" ] || ! kill -0 "$runner" 2>/dev/null; then
                break
            fi ;;
    esac
    usleep 50000
    count=$((count + 1))
done
if [ "$count" -ge 90 ]; then
    echo "The Kindle did not return to Home after opening the tile."
    exit 1
fi
stop statusbar >/dev/null 2>&1 || :

read -r ready _ </proc/uptime
echo "Uptime at launch: ${2:-unknown}. Launcher handoff: $ready (${runner:+Library runner }${active})."
"$app/kstack" "${3:---reader}" "$state" &
child=$!
printf '%s\n' "$child" >"$lock/pid"
wait "$child"
status=$?
child=
echo "kstack exited with status $status."
exit "$status"
