# Diagrams

The README's diagrams, written in [D2](https://d2lang.com). Each `.d2` holds
structure and classes only; `render.py` (copied unchanged from
`pinkha-app/.github`) supplies the Pinkha palette, 22 px text and 3 px strokes,
and renders every diagram twice, dark and light.

```bash
cd utilities/docs/diagrams
for f in *.d2; do ./render.py "$f" .; done
```

Check the dark render as an image before committing:
`qlmanage -t -s 1400 -o /tmp architecture-dark.svg`.
