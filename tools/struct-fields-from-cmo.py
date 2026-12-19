#!/usr/bin/env python3
"""Field name, offset and size of every settings store, from the C typedefs an ASUS .CMO carries.

usage: struct-fields-from-cmo.py <file.CMO> > struct-fields.tsv      (needs: pip install uefi_firmware)
Output: struct name, field path, offset, size (one line per scalar; arrays get [i])."""
import re, sys
from uefi_firmware import efi_compressor
raw = open(sys.argv[1], 'rb').read()
t = efi_compressor.EfiDecompress(raw, len(raw)).decode('latin1')
SIZES = {'UINT8': 1, 'BOOLEAN': 1, 'CHAR8': 1, 'UINT16': 2, 'CHAR16': 2, 'UINT32': 4, 'UINT64': 8, 'INT8': 1,
         'INT16': 2, 'INT32': 4, 'INT64': 8}
types = {}
for m in re.finditer(r'typedef struct\s*\w*\s*\{(.*?)\}\s*(\w+)\s*;', t, re.S):
    fields = []
    for line in m.group(1).splitlines():
        f = re.match(r'\s*(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;', line)
        if f:
            fields.append((f.group(1), f.group(2), int(f.group(3), 0) if f.group(3) else None))
    types[m.group(2)] = fields
def walk(typ, prefix, off, out):
    for ftyp, fname, count in types[typ]:
        for i in range(count or 1):
            path = f'{prefix}{fname}' + (f'[{i}]' if count else '')
            if ftyp in SIZES:
                out.append((path, off, SIZES[ftyp])); off += SIZES[ftyp]
            else:
                off = walk(ftyp, path + '.', off, out)
    return off
for m in re.finditer(r'\$ProfileData\((\w+)\)', t):
    name = m.group(1)
    if name in types:
        out = []; walk(name, '', 0, out)
        for path, off, size in out:
            print(f'{name}\t{path}\t{off}\t{size}')
