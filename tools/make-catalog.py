#!/usr/bin/env python3
"""Build BiosTuner's settings catalogue for one BIOS version from IFRExtractor-RS dumps of its setup formsets.

usage: make-catalog.py --bios 1805 --board "ROG STRIX X870-I GAMING WIFI" --fields struct-fields.tsv \
           --formset setup=<setup .ifr.txt> --formset aod=<...> --formset cbs=<...> --formset pbs=<...> > catalog.json

The .ifr.txt files come from `ifrextractor <module>.efi verbose` (IFRExtractor-RS) on the modules of the BIOS image
(see catalog/README.md for BIOS 1805). struct-fields.tsv comes from tools/struct-fields-from-cmo.py.

Output (JSON): stores (UEFI variable name, GUID, size, how Windows can write it), forms (menu tree) and items (every
setup question: store, offset, size, kind, options, range, default, conditions). Conditions are the BIOS's own
SuppressIf / GrayOutIf / DisableIf expressions in postfix order, question ids resolved to item ids, so the app can
show and hide items exactly as the setup screen does."""
import argparse, json, re, sys

# Stores Windows can write (BIOS 1805, verified 2026-12-19; see outputs/tools/pc-tuning/README.md):
#   direct: SetFirmwareEnvironmentVariableEx accepts runtime writes (AMD Overclocking)
#   wmi:    the ASUS WMI interface (root\wmi ASUSManagement SetOptionData) writes it by field name in SMM
STRUCT_OF = {'Setup': 'SETUP_DATA', 'AodSetupRpl': 'AOD_CONFIG_RPL', 'AmdSetupRPL': 'CBS_CONFIG',
             'VARSTORE_OCMR_SETTINGS_NAME': 'VARSTORE_OCMR_SETTINGS', 'AMD_PBS_SETUP': 'AMD_PBS_SETUP_OPTION',
             'UsbSupport': 'USB_SUPPORT_SETUP', 'NetworkStackVar': 'NETWORK_STACK',
             'AsusQFanSetupData': 'ASUS_QFAN_SETUP_DATA', 'AsusHwmSetupOneof': 'ASUS_HWM_SETUP_ONEOF',
             'SetupLedData': 'SETUP_LED_DATA', 'AMITSESetup': 'AMITSESETUP'}
ROUTE = {'AodSetupRpl': 'direct', 'Setup': 'wmi'}
# Options the ASUS WMI dispatcher maps itself (module 6B35FEF5): (store, field) -> option name.
CURATED = {('NetworkStackVar', 'Enable'): 'NetworkStackEnable', ('NetworkStackVar', 'Ipv4Pxe'): 'Ipv4Pxe',
           ('NetworkStackVar', 'Ipv6Pxe'): 'Ipv6Pxe', ('UsbSupport', 'UsbXhciHandoff'): 'UsbXhciHandoff',
           ('UsbSupport', 'UsbLegacySupport'): 'UsbLegacySupport', ('AMITSESetup', 'AMISilentBoot'): 'AMISilentBoot'}
EXPR = {'EqIdVal', 'EqIdValList', 'EqIdId', 'True', 'False', 'Not', 'And', 'Or', 'QuestionRef1', 'Uint8', 'Uint16',
        'Uint32', 'Uint64', 'Equal', 'NotEqual', 'GreaterEqual', 'GreaterThan', 'LessEqual', 'LessThan', 'BitwiseAnd',
        'BitwiseOr', 'One', 'Zero', 'Ones'}
QUESTIONS = {'OneOf', 'Numeric', 'CheckBox', 'String', 'OrderedList', 'Password'}
LINE = re.compile(r'^0x([0-9A-F]+):\s*(\w+)\s?(.*?)\s*\{ ([0-9A-F ]+) \}\s*$')


def lines(path):
    """IFR text lines with continuation lines (help texts with line breaks) joined."""
    out = []
    for ln in open(path, encoding='utf-8', errors='replace').read().splitlines():
        if re.match(r'0x[0-9A-F]+:', ln) or not out:
            out.append(ln)
        else:
            out[-1] += ' ' + ln.strip()
    return out


def field(text, key, tail=True):
    """Value of `key: value` in an IFR line; after QuestionFlags when tail (help texts may hold `x: y`)."""
    if tail and 'QuestionFlags:' in text:
        text = text[text.index('QuestionFlags:'):]
    m = re.search(r'\b' + key + r': ("(?:[^"\\]|\\.)*"|\[[^\]]*\]|[^,{]+)', text)
    if not m:
        return None
    v = m.group(1).strip()
    return v[1:-1] if v.startswith('"') else v


def prompt_help(text):
    m = re.match(r'Prompt: "(.*?)", Help: "(.*?)", QuestionFlags', text)
    if m:
        return m.group(1), m.group(2)
    m = re.match(r'Prompt: "(.*?)", Help: "(.*?)"', text)
    return (m.group(1), m.group(2)) if m else ('', '')


def num(v):
    return int(v, 0) if v is not None else None


def parse(key, path):
    stores, forms, items, qid_item, refs = {}, {}, [], {}, []
    stack = []               # (op, payload)
    pending = None           # the condition whose expression is being read
    cur_form = None
    q = None                 # the question whose scope we are in
    for ln in lines(path):
        m = LINE.match(ln)
        if not m:
            continue
        op, text, raw = m.group(2), m.group(3), m.group(4).split()
        scoped = len(raw) > 1 and int(raw[1], 16) & 0x80
        if op == 'End':
            if stack:
                top = stack.pop()
                if top[0] in QUESTIONS:
                    q = None
            pending = None
            continue
        if pending is not None and op in EXPR:
            # An expression opcode can open a scope of its own (scope bit, e.g. "12 86" EqIdVal); its End closes that
            # scope, not the condition, so it goes on the stack like any other scope.
            if scoped:
                stack.append((op, None))
            if op == 'EqIdVal':
                pending['e'].append(['eq', f'{key}/{field(text, "QuestionId", False)}', num(field(text, 'Value', False))])
            elif op == 'EqIdValList':
                vals = [int(x) for x in re.findall(r'\d+', field(text, 'Values', False) or '')]
                pending['e'].append(['in', f'{key}/{field(text, "QuestionId", False)}', vals])
            elif op == 'EqIdId':
                pending['e'].append(['eqid', f'{key}/{field(text, "QuestionId", False)}', f'{key}/{field(text, "OtherQuestionId", False)}'])
            elif op == 'QuestionRef1':
                pending['e'].append(['ref', f'{key}/{field(text, "QuestionId", False)}'])
            elif op.startswith('Uint'):
                pending['e'].append(['const', num(field(text, 'Value', False))])
            else:
                pending['e'].append([{'True': 'true', 'False': 'false', 'Not': 'not', 'And': 'and', 'Or': 'or',
                                      'Equal': '==', 'NotEqual': '!=', 'GreaterEqual': '>=', 'GreaterThan': '>',
                                      'LessEqual': '<=', 'LessThan': '<', 'BitwiseAnd': '&', 'BitwiseOr': '|',
                                      'One': 'one', 'Zero': 'zero', 'Ones': 'ones'}[op]])
            continue
        pending = None
        if op in ('VarStore', 'VarStoreEfi'):
            stores[field(text, 'VarStoreId', False)] = {'name': field(text, 'Name', False), 'guid': field(text, 'Guid', False).lower(),
                                                        'size': num(field(text, 'Size', False))}
        elif op == 'Form':
            cur_form = f'{key}/{field(text, "FormId", False)}'
            forms.setdefault(cur_form, {'id': cur_form, 'title': field(text, 'Title', False), 'parent': None, 'prompt': None})
        elif op in ('SuppressIf', 'GrayOutIf', 'DisableIf'):
            pending = {'t': {'SuppressIf': 'suppress', 'GrayOutIf': 'grayout', 'DisableIf': 'disable'}[op], 'e': []}
            stack.append((op, pending))
            continue
        elif op == 'Ref':
            p, _ = prompt_help(text)
            target = field(text, 'FormId')
            if target:
                refs.append((cur_form, f'{key}/{target}', p, [dict(c) for o, c in stack if o in ('SuppressIf', 'GrayOutIf', 'DisableIf')]))
        elif op in QUESTIONS:
            p, h = prompt_help(text)
            vs = stores.get(field(text, 'VarStoreId'), {})
            kind = {'OneOf': 'oneof', 'Numeric': 'numeric', 'CheckBox': 'check', 'String': 'string',
                    'OrderedList': 'list', 'Password': 'password'}[op]
            if op == 'String':
                off, size = num(field(text, 'VarStoreInfo')), 2 * num(field(text, 'MaxSize') or '0')
            else:
                off = num(field(text, 'VarOffset'))
                size = (num(field(text, 'Size')) or 8) // 8 if op in ('OneOf', 'Numeric') else 1
            q = {'id': f'{key}/{field(text, "QuestionId")}', 'form': cur_form, 'kind': kind, 'prompt': p, 'help': h,
                 'store': vs.get('name'), 'offset': off, 'size': size, 'options': [], 'default': None,
                 'min': num(field(text, 'Min')), 'max': num(field(text, 'Max')), 'step': num(field(text, 'Step')),
                 'cond': [dict(c) for o, c in stack if o in ('SuppressIf', 'GrayOutIf', 'DisableIf')]}
            if op == 'CheckBox':
                q['default'] = 1 if field(text, 'Default') == 'Enabled' else 0
                q['options'] = [[0, 'Disabled'], [1, 'Enabled']]
            items.append(q)
            qid_item[q['id']] = q
        elif op == 'OneOfOption' and q is not None:
            mo = re.match(r'Option: "(.*?)" Value: (\d+)(.*)', text)
            if mo:
                opt = [int(mo.group(2)), mo.group(1)]
                cond = [dict(c) for o, c in stack if o in ('SuppressIf',) ]
                own = [c for c in cond if c not in q['cond']]
                if own:
                    opt.append(own)
                q['options'].append(opt)
                if ', Default' in mo.group(3) and q['default'] is None:
                    q['default'] = int(mo.group(2))
        elif op == 'Default' and q is not None and q['default'] is None:
            v = field(text, 'Value', False)
            if v is not None and re.fullmatch(r'-?\d+|0x[0-9A-Fa-f]+', v):
                q['default'] = num(v)
        if scoped:
            stack.append((op, None))
    for parent, child, p, cond in refs:
        if child in forms and forms[child]['parent'] is None and child != parent:
            forms[child]['parent'], forms[child]['prompt'], forms[child]['cond'] = parent, p, cond
    return stores, forms, items


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--bios', required=True)
    ap.add_argument('--board', required=True)
    ap.add_argument('--fields', required=True)
    ap.add_argument('--formset', action='append', required=True)
    a = ap.parse_args()
    fields = {}
    for ln in open(a.fields):
        s, path, off, size = ln.rstrip('\n').split('\t')
        fields.setdefault(s, {})[(int(off), int(size))] = path
    stores, forms, items = {}, {}, []
    for spec in a.formset:
        key, path = spec.split('=', 1)
        st, fo, it = parse(key, path)
        for v in st.values():
            stores.setdefault(v['name'], v)
        forms.update(fo)
        items.extend(it)
    for s in stores.values():
        s['route'] = ROUTE.get(s['name'], 'readonly')
        s['struct'] = STRUCT_OF.get(s['name'])
    for it in items:
        st = stores.get(it['store'] or '', {})
        name = fields.get(st.get('struct'), {}).get((it['offset'], it['size'])) if it['offset'] is not None else None
        it['field'] = name
        route = st.get('route', 'readonly')
        if it['kind'] in ('string', 'password', 'list'):
            route = 'readonly'
        if route == 'wmi' and not name:
            route = 'readonly'
        if (it['store'], name) in CURATED:
            route, it['wmi'] = 'wmi', CURATED[(it['store'], name)]
        elif route == 'wmi':
            it['wmi'] = name
        it['route'] = route
    # AMD Overclocking's per-core Curve Optimizer lines are made at run time by AMD's driver, so they are not in
    # the forms: add them from the struct, shown when "Curve Optimizer" is Per Core, for the 16 cores of this CPU.
    co = next((i for i in items if i['store'] == 'AodSetupRpl' and i['prompt'] == 'Curve Optimizer'), None)
    aod = fields.get('AOD_CONFIG_RPL', {})
    if co:
        off_of = {p: o for (o, s), p in aod.items()}
        cond = co['cond'] + [{'t': 'suppress', 'e': [['eq', co['id'], 2], ['not']]}]
        for core in range(16):
            for part, opts, size in (('Sign', [[0, 'Positive'], [1, 'Negative']], 1), ('Magnitude', None, 2)):
                path = f'AodPerCoreCurveOptimizer{part}[{core}]'
                items.append({'id': f'aod/percore-{part.lower()}-{core}', 'form': co['form'], 'kind': 'oneof' if opts else 'numeric',
                              'prompt': f'Core {core} Curve Optimizer {part}', 'help': f'Curve Optimizer {part.lower()} of core {core} (used when Curve Optimizer is Per Core).',
                              'store': 'AodSetupRpl', 'offset': off_of[path], 'size': size, 'options': opts or [], 'default': 0,
                              'min': None if opts else 0, 'max': None if opts else 60, 'step': None if opts else 1,
                              'cond': cond, 'field': path, 'route': 'direct'})
    json.dump({'bios': a.bios, 'board': a.board, 'stores': sorted(stores.values(), key=lambda s: s['name']),
               'forms': list(forms.values()), 'items': items}, sys.stdout, separators=(',', ':'))


if __name__ == '__main__':
    main()
