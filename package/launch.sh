#!/bin/sh

set -u
app=/mnt/us/kstack
lock=/tmp/kstack-reader
export DISPLAY=${DISPLAY:-:0}

if [ "${1:-}" != "--detached" ]; then
    read -r launched _ </proc/uptime
    setsid sh "$0" --detached "$launched" "${1:---reader}" </dev/null >/dev/null 2>&1 &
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

# The Library runner brings Home back after the scriptlet exits. Let it
# finish before we open the webview and take over the screen.
sleep 2
stop statusbar >/dev/null 2>&1 || :
lipc-set-prop com.lab126.appmgrd start 'app://com.lab126.webview/?url=x' || exit 1
count=0
until [ "$(lipc-get-prop com.lab126.appmgrd activeApp 2>/dev/null)" = com.lab126.webview ]; do
    if [ "$count" -ge 60 ]; then
        echo "The Kindle did not open the blank webview."
        exit 1
    fi
    usleep 50000
    count=$((count + 1))
done

read -r ready _ </proc/uptime
echo "Uptime at launch: ${2:-unknown}. Webview ready: $ready."
"$app/kstack" "${3:---reader}" "$state" &
child=$!
printf '%s\n' "$child" >"$lock/pid"
wait "$child"
status=$?
child=
echo "kstack exited with status $status."
exit "$status"
