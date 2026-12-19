#!/bin/sh
# The settings catalogue of one BIOS version, from ASUS's .CAP:
#   tools/make-catalog-from-capsule.sh <BIOS.CAP> <version> [board]   -> catalog/<version>/{catalog.json,struct-fields.tsv}
# Needs UEFIExtract (LongSoft UEFITool A68) and ifrextractor (LongSoft IFRExtractor-RS 1.6.0) on PATH or in /opt, and
# python3. The setup forms used: ASUS setup 899407D7 (Main, Ai Tweaker, Advanced, Monitor, Boot, Tool), AMD
# Overclocking A2F41B2D (AodSetupRpl), AMD CBS F21E82E7 (AmdSetupRPL), AMD PBS BBB77CB9.
set -e
CAP=$1; VER=$2; BOARD=${3:-ROG STRIX X870-I GAMING WIFI}
HERE=$(cd "$(dirname "$0")/.." && pwd)
UE=$(command -v uefiextract || echo /opt/uefiextract); IFR=$(command -v ifrextractor || echo /opt/ifrextractor)
W=$(mktemp -d)
cp "$CAP" "$W/bios.cap"
(cd "$W" && "$UE" bios.cap all >/dev/null 2>&1 || true)
mkdir -p "$W/m"
for pair in setup=899407D7 aod=A2F41B2D cbs=F21E82E7 pbs=BBB77CB9; do
  key=${pair%%=*}; guid=${pair#*=}
  body=$(find "$W/bios.cap.dump" -path "*[0-9] $guid-*/*PE32 image section/body.bin" | head -1)
  [ -n "$body" ] || { echo "no module $guid in $CAP" >&2; exit 1; }
  cp "$body" "$W/m/$key.efi"
  (cd "$W/m" && "$IFR" "$key.efi" verbose >/dev/null 2>&1 || true)
done
mkdir -p "$HERE/catalog/$VER"
python3 "$HERE/tools/struct-fields-from-firmware.py" "$W/bios.cap.dump" > "$HERE/catalog/$VER/struct-fields.tsv"
python3 "$HERE/tools/make-catalog.py" --bios "$VER" --board "$BOARD" --fields "$HERE/catalog/$VER/struct-fields.tsv" \
  --formset setup="$W/m/setup.efi.0.0.en-US.uefi.ifr.txt" --formset aod="$W/m/aod.efi.0.0.en-US.uefi.ifr.txt" \
  --formset cbs="$W/m/cbs.efi.0.0.en-US.uefi.ifr.txt" --formset pbs="$W/m/pbs.efi.0.0.en-US.uefi.ifr.txt" \
  > "$HERE/catalog/$VER/catalog.json"
rm -rf "$W"
echo "catalog/$VER: $(python3 -c "import json,sys; c=json.load(open('$HERE/catalog/$VER/catalog.json')); print(len(c['items']), 'settings,', len(c['forms']), 'pages')")"
