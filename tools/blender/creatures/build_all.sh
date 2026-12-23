#!/usr/bin/env bash
# Rebuilds every creature model into assets/models/creatures and every race's first person arms into
# assets/models/arms. Usage: tools/blender/creatures/build_all.sh [name ...]
# BLENDER points at Blender 4.5; LUNGJA_SOURCES at the downloaded sources (the Poly Haven street rat:
# polyhaven/street_rat/street_rat_2k.gltf, from https://polyhaven.com/a/street_rat). The pixie's body is a MakeHuman
# person (tools/blender/people/pixie_body.json), built first into $LUNGJA_SOURCES/build; that needs MPFB and the
# MakeHuman packs in BLENDER_USER_RESOURCES, as for the people.
set -euo pipefail
cd "$(dirname "$0")/../../.."
BLENDER="${BLENDER:-$HOME/.local/opt/blender-4.5.17-linux-x64/blender}"
names=("$@")
[ ${#names[@]} -gt 0 ] || names=(wolf dire_wolf bear polar_bear rat giant_rat serpent pixie horse donkey dragon_ruby dragon_emerald dragon_sapphire dragon_golden)
mkdir -p assets/models/creatures assets/models/arms
SOURCES="${LUNGJA_SOURCES:-$HOME/.local/share/lungja-assets/sources}"
if [[ " ${names[*]} " == *" pixie "* ]]; then
    mkdir -p "$SOURCES/build"
    "$BLENDER" -b --python tools/blender/build_person.py -- tools/blender/people/pixie_body.json assets/models/kaykit/Knight.glb "$SOURCES/build/pixie_body.glb" 2>&1 | grep -E "^BUILT|Error"
fi
for n in "${names[@]}"; do
    "$BLENDER" -b --python tools/blender/creatures/build_creature.py -- "$n" "assets/models/creatures/$n.glb" 2>&1 | grep -E "^BUILT|Error" &
done
wait
for race in human dwarf elf orc goblin; do
    "$BLENDER" -b --python tools/blender/build_arms.py -- "assets/models/people/${race}_male_warrior.glb" assets/models/arms "$race" 2>&1 | grep -E "^BUILT|Error" &
done
wait
