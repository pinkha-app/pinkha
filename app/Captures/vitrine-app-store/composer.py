#!/usr/bin/env python3
"""Compose the App Store showcase images in the look of pinkha.app.

    uv run --with pillow python3 app/Captures/vitrine-app-store/composer.py

Second draft, 2026-12-09. The first one invented a dark look; the author asked
for the site's. Everything below comes from `pinkha-app/landing-page`:

    palette     src/styles/global.css      cream paper, terracotta clay, ink
    type        Fraunces (titles, serif)   OFL, vendored in `polices/`
    copy        src/i18n/ui.ts → hero      "Take a leaf." / "Grow a library."
    doodles     src/components/Decor.astro leaf, feather, sprig, pen, ink drop
    bowl        public/icons/bowl.png = app/Pinkha.icon/Assets/bol.png

Sizes, checked by ONT against Apple on 2026-12-03:

    en-tete     3840 x 1646   21:9   EXACT size
    recherche   3840 x 2560   3:2    within 1920x1280 - 3840x2560

No transparency: both are flattened to RGB.
"""
import re
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ICI = Path(__file__).resolve().parent
APP = ICI.parents[1]
BOL = APP / "Pinkha.icon" / "Assets" / "bol.png"
CAPTURES = APP / "Captures" / "iphone-6.9"
SANS = "/System/Library/Fonts/SFNS.ttf"

# The site's palette (global.css, @theme).
CREAM_50 = (0xFA, 0xF6, 0xF0)
CREAM_100 = (0xF4, 0xEC, 0xDF)
CREAM_200 = (0xE8, 0xDC, 0xC4)
CLAY_100 = (0xF0, 0xD4, 0xB8)
CLAY_200 = (0xE0, 0xAD, 0x7E)
CLAY_300 = (0xC9, 0x87, 0x4F)
CLAY_400 = (0xA8, 0x68, 0x38)
CLAY_500 = (0x7E, 0x49, 0x23)
INK_500 = (0x3A, 0x2A, 0x1F)
INK_900 = (0x18, 0x10, 0x0A)

# The screens shown. Not `02-leaf.png`: its blue "Ocean" cover breaks the
# cream-and-clay palette (author, 2026-12-09), and no cover of the app is in
# clay tones. The library and the book carry no coloured cover.
ECRANS = ("01-library.png", "03-book.png")

# The camera cutout of a 1320 x 2868 capture, measured on one that shows it.
CAMERA = (472, 42, 847, 151)

# The site's hero copy (ui.ts, English).
EYEBROW = "PINKHA · NATIVE NOTES"
TITLE_1 = "Take a leaf."
TITLE_2 = "Grow a library."
BASELINE = "iPhone · iPad — built in Rust, open source."

# Decor.astro, path for path. Each shape: its viewBox and its strokes, in the
# SVG subset the site uses (M, L, C, Z).
DOODLES = {
    "leaf": ((80, 100), [
        "M40 6 C 18 28, 8 56, 26 86 C 34 92, 46 92, 54 86 C 72 56, 62 28, 40 6 Z",
        "M40 12 L 40 90", "M40 28 L 24 38", "M40 28 L 56 38", "M40 48 L 22 60",
        "M40 48 L 58 60", "M40 68 L 28 76", "M40 68 L 52 76"]),
    "pen": ((90, 90), [
        "M68 14 L 80 26 L 36 70 L 18 76 L 24 58 Z", "M24 58 L 36 70", "M60 22 L 72 34"]),
    "feather": ((60, 120), [
        "M30 8 C 12 24, 6 56, 14 82 L 30 70 L 46 82 C 54 56, 48 24, 30 8 Z",
        "M30 18 L 30 115", "M30 30 L 22 34", "M30 30 L 38 34", "M30 44 L 18 48",
        "M30 44 L 42 48", "M30 58 L 20 61", "M30 58 L 40 61"]),
    "sprig": ((100, 60), [
        "M6 50 C 30 40, 60 25, 94 12",
        "M28 38 C 22 30, 26 22, 36 24 C 32 32, 30 38, 28 38 Z",
        "M48 28 C 40 22, 42 12, 54 12 C 52 22, 50 28, 48 28 Z",
        "M70 20 C 66 12, 70 4, 80 6 C 76 14, 72 20, 70 20 Z"]),
}


def fraunces(taille: int, poids: int = 600, italique: bool = False) -> ImageFont.FreeTypeFont:
    """Fraunces as the site renders it.

    The variable font defaults to the extreme display cut (optical size 144),
    thin and high-contrast. The site's static weights are the round, sturdy
    cut of og.png: a small optical size, which is what we ask for here.
    """
    f = ImageFont.truetype(str(ICI / "polices" / ("Fraunces-Italic.ttf" if italique else "Fraunces.ttf")), taille)
    # Axes: optical size, weight, softness, wonky.
    f.set_variation_by_axes([24, poids, 0, 1])
    return f


def espace(d: ImageDraw.ImageDraw, xy, texte: str, f, couleur, tracking: float, centre: bool = False) -> None:
    """Letter-spaced small caps, as the site's eyebrow (tracking 0.25em)."""
    pas = f.size * tracking
    largeur = sum(d.textlength(c, font=f) for c in texte) + pas * (len(texte) - 1)
    x, y = xy
    if centre:
        x -= largeur / 2
    for c in texte:
        d.text((x, y), c, font=f, fill=couleur)
        x += d.textlength(c, font=f) + pas


def trace(chemin: str) -> list[list[tuple[float, float]]]:
    """Turn an SVG path (M, L, C, Z) into polylines, sampling the curves."""
    # The site writes "M40 6": the command is glued to its first number.
    jetons = re.findall(r"[MLCZ]|-?\d+(?:\.\d+)?", chemin)
    traits, courant, i, pos, depart = [], [], 0, (0.0, 0.0), (0.0, 0.0)
    cmd = "M"
    while i < len(jetons):
        t = jetons[i]
        if t in "MLCZ":
            cmd = t
            i += 1
            if cmd == "Z":
                courant.append(depart)
                continue
        if cmd == "M":
            if courant:
                traits.append(courant)
            pos = depart = (float(jetons[i]), float(jetons[i + 1]))
            courant = [pos]
            i += 2
            cmd = "L"
        elif cmd == "L":
            pos = (float(jetons[i]), float(jetons[i + 1]))
            courant.append(pos)
            i += 2
        elif cmd == "C":
            p1, p2, p3 = [(float(jetons[i + k]), float(jetons[i + k + 1])) for k in (0, 2, 4)]
            p0 = pos
            for s in range(1, 25):
                u = s / 24
                courant.append(tuple(
                    (1 - u) ** 3 * p0[j] + 3 * (1 - u) ** 2 * u * p1[j]
                    + 3 * (1 - u) * u ** 2 * p2[j] + u ** 3 * p3[j] for j in range(2)))
            pos = p3
            i += 6
    if courant:
        traits.append(courant)
    return traits


def gribouillis(nom: str, largeur: int, couleur, alpha: int, angle: float) -> Image.Image:
    """One of the site's doodles, as a thin clay ink line."""
    (vw, vh), chemins = DOODLES[nom]
    k = largeur / vw
    im = Image.new("RGBA", (largeur, int(vh * k)), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    for chemin in chemins:
        for trait in trace(chemin):
            d.line([(x * k, y * k) for x, y in trait], fill=couleur + (alpha,),
                   width=max(2, int(1.4 * k)), joint="curve")
    return im.rotate(angle, resample=Image.BICUBIC, expand=True)


def fond(l: int, h: int) -> Image.Image:
    """Cream paper with the hero's three blurred clay blobs."""
    im = Image.new("RGB", (l, h), CREAM_50)
    for (cx, cy, r, couleur, force) in (
        (.50, .45, .55, CLAY_100, 110),
        (.95, .05, .30, CLAY_200, 80),
        (.02, .95, .28, CREAM_200, 150),
    ):
        masque = Image.new("L", (l, h), 0)
        R = r * max(l, h) / 2
        ImageDraw.Draw(masque).ellipse([cx * l - R, cy * h - R, cx * l + R, cy * h + R], fill=force)
        masque = masque.filter(ImageFilter.GaussianBlur(int(R * .45)))
        im = Image.composite(Image.new("RGB", (l, h), couleur), im, masque)
    return im


def bol(hauteur: int) -> Image.Image:
    b = Image.open(BOL).convert("RGBA")
    return b.resize((int(b.width * hauteur / b.height), hauteur), Image.LANCZOS)


def bol_avec_halo(toile: Image.Image, hauteur: int, xy: tuple[int, int]) -> None:
    """The bowl with the site's halo and its warm drop shadow."""
    b = bol(hauteur)
    x, y = xy
    halo = Image.new("L", toile.size, 0)
    ImageDraw.Draw(halo).ellipse([x - b.width * .05, y - b.height * .05,
                                  x + b.width * 1.05, y + b.height * 1.05], fill=110)
    halo = halo.filter(ImageFilter.GaussianBlur(int(hauteur * .18)))
    toile.paste(Image.new("RGBA", toile.size, CLAY_300 + (255,)), (0, 0), halo)
    ombre = Image.new("RGBA", toile.size, (0, 0, 0, 0))
    ombre.paste(CLAY_500 + (70,), (x, y + int(hauteur * .12)), b.split()[3])
    ombre = ombre.filter(ImageFilter.GaussianBlur(int(hauteur * .10)))
    toile.alpha_composite(ombre)
    toile.paste(b, xy, b)


def telephone(nom: str, hauteur: int) -> Image.Image:
    """A screenshot with an iPhone's rounded corners and dark bezel."""
    c = Image.open(CAPTURES / nom).convert("RGB")
    # The simulator draws the camera cutout on some captures and not on others:
    # two phones side by side would not be the same iPhone.
    ImageDraw.Draw(c).rounded_rectangle(CAMERA, radius=(CAMERA[3] - CAMERA[1]) // 2, fill=(0, 0, 0))
    largeur = int(c.width * hauteur / c.height)
    c = c.resize((largeur, hauteur), Image.LANCZOS)
    rayon, bord = int(largeur * .13), max(6, int(largeur * .022))
    cadre = Image.new("RGBA", (largeur + 2 * bord, hauteur + 2 * bord), (0, 0, 0, 0))
    ImageDraw.Draw(cadre).rounded_rectangle(
        [0, 0, cadre.width - 1, cadre.height - 1], radius=rayon + bord, fill=INK_900 + (255,))
    masque = Image.new("L", (largeur, hauteur), 0)
    ImageDraw.Draw(masque).rounded_rectangle([0, 0, largeur - 1, hauteur - 1], radius=rayon, fill=255)
    cadre.paste(c, (bord, bord), masque)
    return cadre


def poser_telephone(toile: Image.Image, t: Image.Image, xy: tuple[int, int]) -> None:
    """With the site's warm clay shadow (rgba(126,73,35,…)), not a grey one."""
    flou = int(t.height * .035)
    o = Image.new("RGBA", toile.size, (0, 0, 0, 0))
    o.paste(CLAY_500 + (90,), (xy[0], xy[1] + flou), t.split()[3])
    o = o.filter(ImageFilter.GaussianBlur(flou))
    toile.alpha_composite(o)
    toile.paste(t, xy, t)


def semer(toile: Image.Image, semis) -> None:
    for nom, largeur, couleur, alpha, angle, (fx, fy) in semis:
        g = gribouillis(nom, largeur, couleur, alpha, angle)
        toile.alpha_composite(g, (int(fx * toile.width), int(fy * toile.height)))


def en_tete() -> Image.Image:
    """3840 x 1646: the site's hero on the left, two phones with room to breathe.

    First pass crowded: the bowl touched the first phone and the second ran
    off the edge. The bowl now sits above the words, as on the site's hero,
    and both phones fit across with a gap and a right margin.
    """
    l, h = 3840, 1646
    im = fond(l, h).convert("RGBA")
    semer(im, [
        ("leaf", 130, CLAY_300, 190, 22, (.465, .10)),
        ("sprig", 230, CLAY_400, 200, 8, (.30, .07)),
        ("feather", 105, CLAY_300, 200, -14, (.47, .70)),
        ("pen", 150, CLAY_400, 170, -18, (.02, .82)),
    ])
    x = int(l * .075)
    bol_avec_halo(im, int(h * .15), (x, int(h * .08)))
    d = ImageDraw.Draw(im)
    espace(d, (x, int(h * .31)), EYEBROW, fraunces(int(h * .034), 500), CLAY_400, .30)
    d.text((x, int(h * .37)), TITLE_1, font=fraunces(int(h * .13)), fill=INK_900)
    d.text((x, int(h * .53)), TITLE_2, font=fraunces(int(h * .13), 600, True), fill=CLAY_500)
    d.text((x, int(h * .76)), BASELINE, font=ImageFont.truetype(SANS, int(h * .038)), fill=INK_500)

    # Two phones, both whole across, cut only by the bottom edge.
    hp = int(h * .86)
    telephones = [telephone(n, hp) for n in ECRANS]
    ecart = int(telephones[0].width * .16)
    marge = int(l * .065)
    x = l - marge - sum(t.width for t in telephones) - ecart
    for i, t in enumerate(telephones):
        poser_telephone(im, t, (x, int(h * .12) + i * int(h * .07)))
        x += t.width + ecart
    return im.convert("RGB")


def recherche() -> Image.Image:
    """3840 x 2560: the site's hero, centred, phones rising from the bottom."""
    l, h = 3840, 2560
    im = fond(l, h).convert("RGBA")
    semer(im, [
        ("leaf", 190, CLAY_300, 200, -22, (.08, .10)),
        ("pen", 220, CLAY_400, 190, 18, (.84, .12)),
        ("feather", 150, CLAY_300, 220, 14, (.05, .55)),
        ("sprig", 330, CLAY_400, 220, -8, (.83, .55)),
    ])
    bh = int(h * .11)
    bol_avec_halo(im, bh, ((l - bol(bh).width) // 2, int(h * .045)))
    d = ImageDraw.Draw(im)
    espace(d, (l // 2, int(h * .19)), EYEBROW, fraunces(int(h * .024), 500), CLAY_400, .30, centre=True)
    d.text((l // 2, int(h * .225)), TITLE_1, font=fraunces(int(h * .092)), fill=INK_900, anchor="ma")
    d.text((l // 2, int(h * .325)), TITLE_2, font=fraunces(int(h * .092), 600, True), fill=CLAY_500, anchor="ma")

    hp = int(h * .72)
    telephones = [telephone(n, hp) for n in ECRANS]
    ecart = int(telephones[0].width * .22)
    x = (l - sum(t.width for t in telephones) - ecart) // 2
    for i, t in enumerate(telephones):
        poser_telephone(im, t, (x, int(h * .47) + i * int(h * .04)))
        x += t.width + ecart
    return im.convert("RGB")


if __name__ == "__main__":
    for nom, fabrique, taille in (
        ("en-tete-3840x1646.png", en_tete, (3840, 1646)),
        ("recherche-3840x2560.png", recherche, (3840, 2560)),
    ):
        image = fabrique()
        assert image.size == taille and image.mode == "RGB", (nom, image.size, image.mode)
        image.save(ICI / nom, optimize=True)
        print(f"{nom}  {image.size[0]}x{image.size[1]}  {image.mode}")
