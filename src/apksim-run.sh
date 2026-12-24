legacy_init=$1
module=$2
variant=$3
apk=${4:-}
a=$(command -v adb || printf '%s' "${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb")
[ -x "$a" ] || fail 'ADB not found.'
apksim=$(command -v apksim || :)
[ -n "$apksim" ] || for candidate in "${HOME:-}/.local/bin/apksim" /opt/homebrew/bin/apksim /usr/local/bin/apksim; do
    [ -x "$candidate" ] && { apksim=$candidate; break; }
done
if [ -z "$apk" ]; then
    case "$module" in :*) ;; *) fail 'Select an app module.' ;; esac
    case "$variant" in ''|*[!a-zA-Z0-9_-]*) fail 'Select a supported variant.' ;; esac
    tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/openidea-android.XXXXXXXX")
    trap 'rm -rf "$tmp_dir"' EXIT
    printf '%s\n' "$legacy_init" > "$tmp_dir/apks.gradle"
    task_prefix=$module
    [ "$module" = ":" ] || task_prefix=$module:
    run_gradle "${task_prefix}assemble$(printf '%.1s' "$variant" | tr '[:lower:]' '[:upper:]')$(printf '%s' "$variant" | cut -c 2-)" \
        -I "$tmp_dir/apks.gradle" "-PopenideaAndroidModule=$module" \
        "-PopenideaAndroidVariant=$variant" "-PopenideaAndroidApkPath=$tmp_dir/apk-path"
    IFS= read -r apk < "$tmp_dir/apk-path" || :
fi
[ -f "$apk" ] || fail 'No APK at the selected path.'
install_apk() {
    "$a" -s "$1" install -r "$apk" || fail 'Could not install the build.'
    printf 'Installed the build into apksim (%s).\n' "$1"
    exit 0
}
if [ -n "$apksim" ]; then
    apksim_serial() {
        for s in $("$a" devices 2>/dev/null | awk 'NR>1 && $2=="device" {print $1}'); do
            case "$s" in emulator-*) ;; *) continue ;; esac
            n=$("$a" -s "$s" emu avd name 2>/dev/null | tr -d '\r' | awk 'NF && $0 != "OK" {print; exit}')
            [ "$n" = apksim_phone ] && { printf '%s\n' "$s"; return 0; }
        done
        return 1
    }
    serial=$(apksim_serial) && install_apk "$serial"
    log=${TMPDIR:-/tmp}/openidea-apksim.log
    if command -v setsid >/dev/null 2>&1; then
        setsid "$apksim" --window front --adb emulator "$apk" </dev/null >"$log" 2>&1 &
    else
        nohup "$apksim" --window front --adb emulator "$apk" </dev/null >"$log" 2>&1 &
    fi
    attempt=0
    while [ "$attempt" -lt 180 ]; do
        serial=$(apksim_serial) && { printf 'Started apksim on %s.\n' "$serial"; exit 0; }
        attempt=$((attempt + 1)); sleep 1
    done
    fail "apksim did not connect to adb within 180 s. Log: $log"
fi
d=$(command -v docker || :)
[ -n "$d" ] || fail 'Install apksim (https://apksim.dev) or Docker.'
"$d" info >/dev/null 2>&1 || fail 'Docker daemon is not reachable.'
c=openidea-apksim
cport() { "$d" port "$c" 5600/tcp 2>/dev/null | head -1 | sed 's/.*://'; }
image=${APKSIM_IMAGE:-ghcr.io/aglose/apksim:latest}
p=$(cport)
started=0
if [ -z "$p" ]; then
"$d" rm -f "$c" >/dev/null 2>&1||:
"$d" run -d --rm --init --name "$c" -p 127.0.0.1::5600 \
    -v "$(dirname "$apk"):/work" "$image" --control-bind 0.0.0.0 --control 7400 --adb 5600 \
    "/work/$(basename "$apk")" >/dev/null || fail 'Could not start apksim Docker.'
started=1
attempt=0
while [ "$attempt" -lt 60 ] && [ -z "$p" ]; do
sleep 1; attempt=$((attempt + 1)); p=$(cport)
done
[ -n "$p" ] || fail 'apksim container published no adb port.'
fi
serial=127.0.0.1:$p
attempt=0
while [ "$attempt" -lt 180 ]; do
    "$a" connect "$serial" >/dev/null 2>&1 || :
    [ "$("$a" -s "$serial" get-state 2>/dev/null || :)" = device ] || { attempt=$((attempt + 1)); sleep 1; continue; }
    [ "$started" = 1 ] && { printf 'Started apksim in Docker (%s).\n' "$serial"; exit 0; }
    install_apk "$serial"
done
fail "apksim in Docker did not accept adb within 180 s."