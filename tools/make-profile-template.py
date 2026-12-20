#!/usr/bin/env python3
"""catalog/<bios>/profile-template.cmo: the .CMO text of a BIOS version with every settings block zeroed.

usage: python3 -I tools/make-profile-template.py <a .CMO saved by that BIOS version> catalog/<bios>/profile-template.cmo
BiosTuner writes profiles on this text (header, typedefs) and fills each $ProfileData(STRUCT) block with the stores it
reads or edits; zeroing keeps no settings from the source profile. Needs: pip install uefi_firmware."""
import re, sys
from uefi_firmware import efi_compressor as e

src, dst = sys.argv[1], sys.argv[2]
raw = open(src, 'rb').read()
text = bytearray(e.EfiDecompress(raw, len(raw)))
n = 0
for m in re.finditer(rb'\$ProfileData\(\w+\)', bytes(text)):
    end = text.find(b'$End', m.end())
    for h in re.finditer(rb'[0-9A-Fa-f]{2}', bytes(text[m.end():end])):
        text[m.end() + h.start():m.end() + h.end()] = b'00'
        n += 1
out = bytes(e.EfiCompress(bytes(text), len(text)))
assert bytes(e.EfiDecompress(out, len(out))) == bytes(text)
open(dst, 'wb').write(out)
print(f'{dst}: {len(out)} bytes, {n} bytes zeroed, text {len(text)} bytes')
