"""Parse Unicode emoji-test.txt + CLDR French annotations into candidates.

Pinned sources (download them, never commit them — only the derived JSON):
  https://www.unicode.org/Public/18.0.0/emoji/emoji-test.txt
  cldr-json 49.0.0, fr: cldr-annotations-full/annotations/fr/annotations.json
                        cldr-annotations-derived-full/annotationsDerived/fr/annotations.json

Keeps fully-qualified emoji without skin-tone or hair modifiers: the picker
offers bases. A base that takes Fitzpatrick modifiers (U+1F3FB–U+1F3FF) gets
`t`, its five toned forms from light to dark, read from the same file's
fully-qualified modifier sequences (RGI_Emoji_Modifier_Sequence and the ZWJ
sequences built on them — the bases are the Emoji_Modifier_Base characters).

Multi-person sequences (🧑‍🤝‍🧑, 💏, 👫…) also come with mixed tones, one per
person; only the five forms where every person has the same tone are kept.

Output: JSON list of groups. Then run renderable_emoji.swift on it.
"""
import json, re, sys
test_path, ann_path, derived_path, out_path = sys.argv[1:5]
groups, group = [], None
line_re = re.compile(r'^([0-9A-F ]+?)\s*;\s*fully-qualified\s*#\s*(\S+)\s+E(\d+\.\d+)\s+(.*)$')
TONES = [0x1F3FB, 0x1F3FC, 0x1F3FD, 0x1F3FE, 0x1F3FF]
HAIR = {0x1F9B0, 0x1F9B1, 0x1F9B2, 0x1F9B3}
VS16 = 0xFE0F
# Toned forms by the key of their base: code points without tones and VS16
# (a toned sequence drops the VS16 its base needs: ☝️ → ☝🏽).
toned = {}
def key(cps):
    return tuple(c for c in cps if c not in TONES and c != VS16)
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
        if any(c in HAIR for c in cps):
            continue
        tones = {c for c in cps if c in TONES}
        if tones:
            if len(tones) == 1:
                toned.setdefault(key(cps), {})[next(iter(tones))] = ''.join(map(chr, cps))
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
matched = set()
for g in groups:
    for e in g['emojis']:
        a = fr.get(e['e']) or fr.get(strip_vs(e['e'])) or {}
        tts = a.get('tts') or []
        e['fr'] = tts[0] if tts else ''
        e['k'] = [k for k in (a.get('default') or []) if k != e['fr']]
        k = key([ord(c) for c in e['e']])
        forms = toned.get(k, {})
        if len(forms) == len(TONES):
            e['t'] = [forms[t] for t in TONES]
            matched.add(k)
orphans = [k for k in toned if k not in matched]
groups = [g for g in groups if g['emojis']]
with open(out_path, 'w', encoding='utf-8') as f:
    json.dump(groups, f, ensure_ascii=False)
print(sum(len(g['emojis']) for g in groups), 'candidates in', len(groups), 'groups;',
      sum(1 for g in groups for e in g['emojis'] if e['fr']), 'with a French name;',
      len(matched), 'take skin tones;', len(orphans), 'uniform toned forms without a base')
