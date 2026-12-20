#!/bin/sh
# Downloads the two LongSoft tools tools/make-catalog-from-capsule.sh needs into /opt (inside the build container):
#   /opt/uefiextract   UEFIExtract of UEFITool A68
#   /opt/ifrextractor  IFRExtractor-RS 1.6.0
set -e
T=$(mktemp -d)
curl -fsSL -o "$T/ue.zip" https://github.com/LongSoft/UEFITool/releases/download/A68/UEFIExtract_NE_A68_x64_linux.zip
curl -fsSL -o "$T/ifr.zip" https://github.com/LongSoft/IFRExtractor-RS/releases/download/v1.6.0/ifrextractor_1.6.0_linux.zip
(cd "$T" && unzip -oq ue.zip && unzip -oq ifr.zip)
install -m 755 "$(find "$T" -type f -iname uefiextract | head -1)" /opt/uefiextract
install -m 755 "$(find "$T" -type f -iname ifrextractor | head -1)" /opt/ifrextractor
rm -rf "$T"
echo "/opt/uefiextract and /opt/ifrextractor installed"
