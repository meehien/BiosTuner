#!/usr/bin/env python3
"""Field name, offset and size of every settings store, from the C typedefs the BIOS image itself carries (the text
ASUS's profile code writes into .CMO files), so that a new BIOS version needs no .CMO.

usage: struct-fields-from-firmware.py <UEFIExtract dump folder of the .CAP> > struct-fields.tsv
The typedef texts are raw sections of the image. The AMD stores have one text per CPU family; this board's CPU
(Granite Ridge, CPUID B40F00h) uses the files 43856DB2-... (CBS_CONFIG) and 467649FB-... (AOD_CONFIG_RPL), as the
setup driver's CPU table says. Output: struct name, field path, offset, size (one line per scalar; arrays get [i])."""
import os, re, sys

FAMILY_FILES = {'CBS_CONFIG': '43856DB2', 'AOD_CONFIG_RPL': '467649FB'}
WANTED = ['SETUP_DATA', 'AMD_PBS_SETUP_OPTION', 'VARSTORE_OCMR_SETTINGS', 'USB_SUPPORT_SETUP', 'NETWORK_STACK',
          'ASUS_QFAN_SETUP_DATA', 'ASUS_HWM_SETUP_ONEOF', 'SETUP_LED_DATA', 'AMITSESETUP', 'CBS_CONFIG', 'AOD_CONFIG_RPL']
SIZES = {'UINT8': 1, 'BOOLEAN': 1, 'CHAR8': 1, 'UINT16': 2, 'CHAR16': 2, 'UINT32': 4, 'UINT64': 8, 'INT8': 1,
         'INT16': 2, 'INT32': 4, 'INT64': 8}


def typedefs(text):
    out = {}
    for m in re.finditer(r'typedef struct\s*\w*\s*\{(.*?)\}\s*(\w+)\s*;', text, re.S):
        fields = []
        for line in m.group(1).splitlines():
            f = re.match(r'\s*(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;', line)
            if f:
                fields.append((f.group(1), f.group(2), int(f.group(3), 0) if f.group(3) else None))
        out[m.group(2)] = fields
    return out


def main():
    general, family = {}, {}
    for root, dirs, files in os.walk(sys.argv[1]):
        if 'body.bin' not in files or dirs:
            continue
        b = open(os.path.join(root, 'body.bin'), 'rb').read()
        if b'typedef struct' not in b:
            continue
        text = b.decode('latin1')
        guid = os.path.basename(os.path.dirname(root)).split(' ')[-1]
        defs = typedefs(text)
        for struct, prefix in FAMILY_FILES.items():
            if guid.startswith(prefix):
                family.update(defs)
        for k, v in defs.items():
            general.setdefault(k, v)
    for name in WANTED:
        types = dict(general)
        if name in FAMILY_FILES:
            types.update(family)
        if name not in types:
            print(f'# {name}: no typedef', file=sys.stderr)
            continue
        out = []

        def walk(typ, prefix, off):
            for ftyp, fname, count in types[typ]:
                for i in range(count or 1):
                    path = f'{prefix}{fname}' + (f'[{i}]' if count else '')
                    if ftyp in SIZES:
                        out.append((path, off, SIZES[ftyp]))
                        off += SIZES[ftyp]
                    else:
                        off = walk(ftyp, path + '.', off)
            return off

        walk(name, '', 0)
        for path, off, size in out:
            print(f'{name}\t{path}\t{off}\t{size}')


if __name__ == '__main__':
    main()
