"""Build the SF Symbols catalogue of the icon picker from the system's own
metadata (CoreGlyphs.bundle): canonical order, categories, search keywords,
release year. Run on a Mac whose SDK matches the app's.

Excluded: symbols restricted to Apple's own use (logos, products), localised
variants (iOS picks those by itself from the language), and anything newer
than the app's deployment target.
"""
import json, plistlib, sys
R = '/System/Library/CoreServices/CoreGlyphs.bundle/Contents/Resources/'
MAX_YEAR = sys.argv[2] if len(sys.argv) > 2 else '2025.1'   # iOS 26.1
LANGS = {'ar', 'hi', 'rtl', 'he', 'ja', 'th', 'zh', 'bn', 'gu', 'kn', 'ko', 'ml', 'mni',
         'mr', 'or', 'pa', 'sat', 'te', 'si', 'ta', 'el', 'ru', 'km', 'my'}
SKIP_CATS = {'all', 'whatsnew', 'draw', 'variable', 'multicolor'}
load = lambda n: plistlib.load(open(R + n, 'rb'))
order = load('symbol_order.plist')
years = load('name_availability.plist')['symbols']
cats = [c['key'] for c in load('categories.plist') if c['key'] not in SKIP_CATS]
sym_cats = load('symbol_categories.plist')
search = load('symbol_search.plist')
restricted = set(load('symbol_restrictions.strings'))
def year_ok(y):
    return tuple(int(p) for p in y.split('.')) <= tuple(int(p) for p in MAX_YEAR.split('.'))
names = set(order)
by_cat = {c: [] for c in cats + ['other']}
for n in order:
    if n in restricted or not year_ok(years.get(n, '9999')):
        continue
    if '.' in n:
        base, suf = n.rsplit('.', 1)
        if suf in LANGS and base in names:
            continue
    first = next((c for c in sym_cats.get(n, []) if c in by_cat), 'other')
    entry = {'n': n}
    if search.get(n):
        entry['k'] = search[n]
    by_cat[first].append(entry)
out = [{'key': c, 'symbols': s} for c, s in by_cat.items() if s]
json.dump(out, open(sys.argv[1], 'w'), ensure_ascii=False, separators=(',', ':'))
print(sum(len(c['symbols']) for c in out), 'symbols in', len(out), 'categories')
