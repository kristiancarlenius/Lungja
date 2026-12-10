#!/usr/bin/env bash
# Rebuilds every character in tools/blender/people/ into assets/models/people/.
# Usage: tools/blender/build_all_people.sh [name ...]   (JOBS=n for parallel builds, PREVIEW=dir for preview pngs)
set -euo pipefail
cd "$(dirname "$0")/../.."
BLENDER="${BLENDER:-$HOME/.local/opt/blender-4.5.17-linux-x64/blender}"
export BLENDER_USER_RESOURCES="${BLENDER_USER_RESOURCES:-$HOME/.local/share/lungja-assets/blender-user}"
JOBS="${JOBS:-4}"
OUT=assets/models/people
LOGS="${LOGS:-${TMPDIR:-/tmp}/lungja-people-logs}"
mkdir -p "$OUT" "$LOGS"

if [ $# -gt 0 ]; then
    specs=()
    for n in "$@"; do specs+=("tools/blender/people/$n.json"); done
else
    specs=(tools/blender/people/*.json)
fi

build() {
    local spec=$1 name
    name=$(basename "$spec" .json)
    if "$BLENDER" -b --python tools/blender/build_person.py -- "$spec" assets/models/kaykit/Knight.glb "$OUT/$name.glb" \
        >"$LOGS/$name.log" 2>&1 && grep -q "^BUILT" "$LOGS/$name.log"; then
        grep "^BUILT" "$LOGS/$name.log"
        if [ -n "${PREVIEW:-}" ]; then
            mkdir -p "$PREVIEW"
            "$BLENDER" -b --python tools/blender/preview.py -- "$OUT/$name.glb" "$PREVIEW/$name.png" >/dev/null 2>&1
        fi
    else
        echo "FAILED $name, see $LOGS/$name.log"
        return 1
    fi
}
export -f build
export BLENDER OUT LOGS PREVIEW
printf '%s\n' "${specs[@]}" | xargs -P "$JOBS" -I{} bash -c 'build {}'
du -ch "$OUT"/*.glb | tail -1
