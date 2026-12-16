"""Parse Unicode emoji-test.txt + CLDR French annotations into candidates.

Keeps fully-qualified emoji without skin-tone or hair modifiers (the picker
offers bases; a later version can add tones). Output: JSON list of groups.
"""
import json, re, sys
test_path, ann_path, derived_path, out_path = sys.argv[1:5]
groups, group, sub = [], None, None
line_re = re.compile(r'^([0-9A-F ]+?)\s*;\s*fully-qualified\s*#\s*(\S+)\s+E(\d+\.\d+)\s+(.*)$')
TONES = {0x1F3FB, 0x1F3FC, 0x1F3FD, 0x1F3FE, 0x1F3FF}
HAIR = {0x1F9B0, 0x1F9B1, 0x1F9B2, 0x1F9B3}
with open(test_path, encoding='utf-8') as f:
    for line in f:
        line = line.rstrip('\n')
        if line.startswith('# group:'):
            group = {'name': line.split(':', 1)[1].strip(), 'emojis': []}
            groups.append(group)
            continue
        m = line_re.match(line)
        if not m or group is None or group['name'] == 'Component':
            continue
        cps = [int(c, 16) for c in m.group(1).split()]
        if any(c in TONES or c in HAIR for c in cps):
            continue
        group['emojis'].append({'e': m.group(2), 'v': m.group(3), 'en': m.group(4)})
def load(p):
    with open(p, encoding='utf-8') as f:
        data = json.load(f)
    root = data.get('annotations') or data.get('annotationsDerived')
    return root['annotations']
fr = {}
for p in (ann_path, derived_path):
    for k, v in load(p).items():
        fr.setdefault(k, v)
def strip_vs(s):
    return s.replace('️', '')
for g in groups:
    for e in g['emojis']:
        a = fr.get(e['e']) or fr.get(strip_vs(e['e'])) or {}
        tts = a.get('tts') or []
        e['fr'] = tts[0] if tts else ''
        e['k'] = [k for k in (a.get('default') or []) if k != e['fr']]
groups = [g for g in groups if g['emojis']]
with open(out_path, 'w', encoding='utf-8') as f:
    json.dump(groups, f, ensure_ascii=False)
print(sum(len(g['emojis']) for g in groups), 'candidates in', len(groups), 'groups;',
      sum(1 for g in groups for e in g['emojis'] if e['fr']), 'with a French name')
