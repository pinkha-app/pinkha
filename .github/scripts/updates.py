"""Les notes des testeurs, tirées de `app/updates.json`.

    python3 .github/scripts/updates.py                      les notes de la dernière bêta
    python3 .github/scripts/updates.py --newer-than ANCIEN  refuse un envoi sans entrée neuve

L'app (écran « Nouveautés ») et le site (pinkha.app/updates) lisent le même
fichier. Modèle repris d'ONT (`scripts/beta-notes.py`).
"""

import argparse
import datetime
import json
import pathlib
import sys

UPDATES = pathlib.Path(__file__).resolve().parents[2] / "app" / "updates.json"
CHANNELS = ("app-store", "beta")
PLATFORMS = ("ios", "macos")
LANGUAGES = ("fr", "en")
# Ce qu'Apple accepte dans les notes d'un build de test.
NOTES_LIMIT = 4000


def problems(entries):
    found = []
    for entry in entries:
        where = f"{entry.get('channel')} {entry.get('version')} {entry.get('date')}"
        if entry.get("channel") not in CHANNELS:
            found.append(f"{where} : channel inconnu")
        if not entry.get("version"):
            found.append(f"{where} : version absente")
        if not entry.get("platforms") or set(entry["platforms"]) - set(PLATFORMS):
            found.append(f"{where} : platforms à prendre dans {PLATFORMS}")
        try:
            datetime.date.fromisoformat(entry["date"])
        except (KeyError, TypeError, ValueError):
            # Une entrée App Store s'écrit avant sa sortie, donc sans date.
            if entry.get("channel") != "app-store" or entry.get("date"):
                found.append(f"{where} : date attendue en AAAA-MM-JJ")
        if not entry.get("highlights"):
            found.append(f"{where} : au moins une nouveauté")
        for highlight in entry.get("highlights", []):
            # Absent : la nouveauté vaut partout.
            if "platforms" in highlight:
                if not highlight["platforms"] or set(highlight["platforms"]) - set(PLATFORMS):
                    found.append(f"{where} : platforms d'une nouveauté à prendre dans {PLATFORMS}")
            if not highlight.get("symbol"):
                found.append(f"{where} : symbol absent")
            for field in ("title", "text"):
                for language in LANGUAGES:
                    words = highlight.get(field, {}).get(language, "")
                    if not words.strip() or "\n" in words:
                        found.append(f"{where} : {field}.{language} attendu sur une ligne")
        if not found and len(notes(entry)) > NOTES_LIMIT:
            found.append(f"{where} : notes de plus de {NOTES_LIMIT} caractères")
    dates = [e["date"] for e in entries if e.get("date")]
    if dates != sorted(dates, reverse=True):
        found.append("les entrées vont de la plus récente à la plus ancienne")
    names = [(e.get("channel"), e.get("version"), e.get("date")) for e in entries]
    if len(set(names)) != len(names):
        found.append("deux entrées pour le même envoi : l'app ne montrerait que la première")
    return found


def notes(entry):
    """Sans ligne vide : `pommier beta` coupe les notes à la première."""
    lines = ["Nouveautés"]
    lines += [f"• {h['title']['fr']} : {h['text']['fr']}" for h in entry["highlights"]]
    return "\n".join(lines)


def latest_beta(entries):
    return next((e for e in entries if e["channel"] == "beta"), None)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--newer-than", type=pathlib.Path, metavar="ANCIEN")
    arguments = parser.parse_args()

    entries = json.loads(UPDATES.read_text(encoding="utf-8"))
    latest = latest_beta(entries)
    if latest is None:
        sys.exit("Aucune entrée beta dans app/updates.json")
    if arguments.newer_than:
        before = json.loads(arguments.newer_than.read_text(encoding="utf-8"))
        if latest in before:
            sys.exit("::error::app/updates.json n'a pas d'entrée beta neuve : l'ajouter avant d'envoyer aux testeurs.")
        print(f"✓ entrée neuve, du {latest['date']}")
        return
    print(notes(latest))


if __name__ == "__main__":
    main()
