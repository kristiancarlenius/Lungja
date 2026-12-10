#!/bin/bash
# Downloads the CC0 / CC-BY source assets that build_weapons.py converts.
#
#   tools/blender/weapons/fetch_sources.sh <sources dir>
#   blender -b --python tools/blender/weapons/build_weapons.py -- <sources dir> assets/models/weapons
#
# SOURCES (licenses and authors are in assets/models/weapons/CREDITS.txt):
#   polyhaven/<id>/     Poly Haven models, 1k glTF with textures
#   oga/                OpenGameArt files, as published
#   polyhaven_tex/      Poly Haven textures (diffuse 1k) for the modelled props
#   ambientcg/          ambientCG paper texture for the spellbook pages
set -euo pipefail
dir=${1:?sources dir}
mkdir -p "$dir"/{polyhaven,oga,polyhaven_tex,ambientcg}
ua="asset-fetch"

for id in ornate_medieval_dagger ornate_medieval_mace ornate_war_hammer kite_shield wooden_axe wooden_axe_02 wooden_axe_03; do
    [ -f "$dir/polyhaven/$id/${id}_1k.gltf" ] && continue
    mkdir -p "$dir/polyhaven/$id"
    curl -sf -A "$ua" "https://api.polyhaven.com/files/$id" | python3 -I -c '
import json, sys
g = json.load(sys.stdin)["gltf"]["1k"]["gltf"]
print(g["url"], g["url"].rsplit("/", 1)[1])
for k, v in g["include"].items():
    print(v["url"], k)' | while read -r url rel; do
        mkdir -p "$(dirname "$dir/polyhaven/$id/$rel")"
        curl -sf -A "$ua" -o "$dir/polyhaven/$id/$rel" "$url"
    done
done

oga="https://opengameart.org/sites/default/files"
for f in "Short%20Sword_0.zip" "Heavy%20Sword.zip" historical_swords_set.blend spear_0.zip twohandedaxe.zip \
         Battleaxe_0.zip "Round%20Shield%201.zip" "Round%20Shield%202.zip" "Kite%20Shield%201.zip"; do
    out="$dir/oga/${f//%20/_}"
    [ -f "$out" ] || curl -sfL --retry 3 -o "$out" "$oga/$f"
done

for id in dark_wood european_walnut_veneer_04 bamboo_veneer brown_leather fine_grained_wood; do
    out="$dir/polyhaven_tex/${id}_diff_1k.jpg"
    [ -f "$out" ] && continue
    url=$(curl -sf -A "$ua" "https://api.polyhaven.com/files/$id" | python3 -I -c '
import json, sys
print(json.load(sys.stdin)["Diffuse"]["1k"]["jpg"]["url"])')
    curl -sf -A "$ua" -o "$out" "$url"
done

if [ ! -f "$dir/ambientcg/Paper001_1K-JPG_Color.jpg" ]; then
    tmp=$(mktemp -d)
    curl -sfL -o "$tmp/p.zip" "https://ambientcg.com/get?file=Paper001_1K-JPG.zip"
    python3 -I -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extract("Paper001_1K-JPG_Color.jpg", sys.argv[2])' \
        "$tmp/p.zip" "$dir/ambientcg"
    rm -rf "$tmp"
fi
echo "sources in $dir"
