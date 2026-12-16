#!/usr/bin/env python3
"""Render every Pinkha diagram twice — dark and light — with one shared style.

    diagrams/render.py                       every *.d2 here → profile/
    diagrams/render.py path/a.d2 out/dir     one diagram, anywhere

Why two files: a GitHub README shows images, not themes. The README picks one
through <picture> and prefers-color-scheme. The author reads in dark mode with
a severe keratoconus, so the dark render is the one that matters; the light
one exists for everyone else.

Why a shared style: every pinkha-app repo draws with the same palette, the
same 22px text and the same 3px strokes, or their diagrams stop looking like
one project. This file is the original; the other repos copy it as is.
Diagrams declare a class (source, tool, data, reader, detail, person, title,
group, arrow, arrow-gold); this script supplies what each class looks like.

Adapted from ONTBible/.github/diagrams/render.py: only THEMES differs.
"""

import pathlib
import subprocess
import sys

# The brand palette (landing-page/src/styles/global.css): ink, cream, clay.
# Dark: ink page, cream text, light clay accents. Light: cream page, ink text,
# deep clay accents. Every foreground (text, gold, copper, line, muted) keeps
# a contrast of 7:1 or more against every background (page, card, group):
# WCAG AAA, because the author reads with low vision. Copper and the group
# fills are nudged off the brand tokens to get there.
THEMES = {
    "dark": dict(page="#18100A", card="#261A13", text="#F4ECDF", gold="#E0AD7E",
                 copper="#DDA26E", line="#E0AD7E", group="#2E2018", muted="#D9C39C"),
    "light": dict(page="#FAF6F0", card="#FFFDF9", text="#18100A", gold="#6E3F1E",
                  copper="#5C321A", line="#261A13", group="#F7F0E4", muted="#3A2A1F"),
}


def style_header(c: dict) -> str:
    box = (f'font-size: 22; font-color: "{c["text"]}"; stroke-width: 3; '
           f'border-radius: 10; fill: "{c["card"]}"')
    # N7 is the background D2 paints behind edge labels; left at its light
    # default, dark labels became ivory on white.
    return f"""
vars: {{ d2-config: {{ pad: 40; theme-overrides: {{ N7: "{c['page']}"; N1: "{c['text']}" }} }} }}
style: {{ fill: "{c['page']}" }}
classes: {{
  source: {{ style: {{ {box}; stroke: "{c['gold']}"; bold: true }} }}
  tool: {{ style: {{ {box}; stroke: "{c['copper']}" }} }}
  data: {{ style: {{ {box}; stroke: "{c['muted']}" }} }}
  reader: {{ style: {{ {box}; stroke: "{c['gold']}" }} }}
  detail: {{ style: {{ {box}; font-size: 20; stroke: "{c['muted']}"; stroke-dash: 4 }} }}
  person: {{ style: {{ {box}; stroke: "{c['gold']}" }} }}
  title: {{ style: {{ {box}; font-size: 26; bold: true; stroke: "{c['gold']}" }} }}
  group: {{ style: {{ fill: "{c['group']}"; stroke: "{c['muted']}"; stroke-width: 2; border-radius: 14 }} }}
  arrow: {{ style: {{ stroke: "{c['line']}"; stroke-width: 3; font-size: 19; font-color: "{c['text']}" }} }}
  arrow-gold: {{ style: {{ stroke: "{c['gold']}"; stroke-width: 4; font-size: 19; font-color: "{c['text']}"; bold: true }} }}
}}
"""


def render(source: pathlib.Path, out_dir: pathlib.Path) -> None:
    body = source.read_text(encoding="utf-8")
    out_dir.mkdir(parents=True, exist_ok=True)
    for theme, colors in THEMES.items():
        staged = out_dir / f".{source.stem}-{theme}.d2"
        staged.write_text(style_header(colors) + body, encoding="utf-8")
        target = out_dir / f"{source.stem}-{theme}.svg"
        try:
            subprocess.run(["d2", "--layout=elk", str(staged), str(target)], check=True,
                           capture_output=True, text=True)
        finally:
            staged.unlink()
        print(f"  {target}")


def main() -> int:
    here = pathlib.Path(__file__).resolve().parent
    if len(sys.argv) == 3:
        render(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
        return 0
    for source in sorted(here.glob("*.d2")):
        render(source, here.parent / "profile")
    return 0


if __name__ == "__main__":
    sys.exit(main())
