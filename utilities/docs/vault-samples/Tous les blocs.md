---
id: 01859c1b-7f0f-4025-af35-b6ef2e213f06
icon: 🧪
cover: "[[_assets/3202ea4c-9e30-4214-853c-7f78d363559a.png]]"
created: 2026-12-16T09:30
pinkha_created: 2026-12-16T09:30:00+01:00
published: 2026-12-01T08:00
pinkha_published: 2026-12-01T08:00:00+01:00
pinkha_pinned: 2026-12-16T10:00:00Z
pinkha_order: 1
pinkha_theme: tranquille
pinkha_accent: purple
pinkha_reader_font_scale: 1.1
pinkha_reader_font_family: Iowan Old Style
pinkha_reader_bold: false
pinkha_reader_line_spacing: 1.4
pinkha_reader_paragraph_spacing: 0.6
pinkha_reader_letter_spacing: 0
pinkha_reader_word_spacing: 0
pinkha_reader_margin_scale: 0.1
pinkha_reader_justify: true
pinkha_reader_dark_variant: false
pinkha_reader_appearance: settings
pinkha_reader_custom_layout: false
---

<!-- pinkha:breadcrumb -->

Chaque bloc de Pinkha, dans la syntaxe recommandée par VAULT-FORMAT.md. Ce paragraphe est la cible d'une référence de bloc. ^p4k9x2

# Titre de niveau 1

## Titre de niveau 2<br>sur deux lignes

### Titre de niveau 3

#### Titre de niveau 4

Du **gras**, de l'*italique*, du ~~barré~~, du <u>souligné</u>, du <span style="color: var(--color-purple)">violet</span>, un [lien externe](https://obsidian.md) et un lien vers [[Références de blocs]], et du `code`.
Ce retour à la ligne simple est un saut de ligne dans le même bloc.

&nbsp;

Le paragraphe vide juste au-dessus est un bloc Text sans texte.

- une puce
- une autre puce
	- une puce enfant (tabulation)

1. premier
2. deuxième
3. troisième

- [ ] une case à cocher
- [x] une case cochée
	- [ ] une case enfant

> Une citation simple.
> Sur deux lignes.

> [!note] 💡
> Un encadré : son icône est son titre (O3, option A).

^callout1

```rust
fn main() {
    println!("Un bloc de code");
}
```

| Plante | Hauteur | Notes |
| --- | --: | :-: |
| *Basilic* | 40 cm | au soleil<br>`a\|b` |
| Menthe | | envahit **tout** |

---

Ci-dessus, un séparateur.

<!-- pinkha:block color="red" background="yellow" -->
Ce paragraphe porte une couleur et un fond de bloc, invisibles dans Obsidian.

\# Ce paragraphe commence par un dièse échappé : ce n'est pas un titre.

Le bloc suivant est une sous-page (bloc Leaf) :

[[Une sous-page]]

Le paragraphe suivant ne contient qu'un lien vers la même sous-page :

[[Une sous-page|Une sous-page]]

Une feuille intégrée (embed interne, O5) :

![[Pain]]

Un embed externe (O5, option A) :

<https://obsidian.md>

Une image (O6, option A) :

![[_assets/3202ea4c-9e30-4214-853c-7f78d363559a.png|240]]
Une légende **riche**, sous l'image.

Un verset (O4, option B) :

> [!verse] Bereshit 1:1-3 — La Bible ONT
> 1 *(texte du verset 1, tel que le cache le garde)* (bereshit / בְּרֵאשִׁית)
> 2 *(texte du verset 2)*
> 3 *(texte du verset 3)*
>
> [Lire sur ontbible.com](https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1-3)

Un livre intégré (bloc Book) :

![[Lectures.base]]
