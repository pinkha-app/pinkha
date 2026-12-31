"""Le fichier des mises à jour tient sa forme, et ses notes arrivent entières."""

import copy
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import updates


class Updates(unittest.TestCase):
    def setUp(self):
        self.entries = json.loads(updates.UPDATES.read_text(encoding="utf-8"))

    def test_the_file_holds_its_shape(self):
        self.assertEqual(updates.problems(self.entries), [])

    def test_the_notes_are_one_paragraph(self):
        # pommier s'arrête à la première ligne vide.
        latest = updates.latest_beta(self.entries)
        notes = updates.notes(latest)
        self.assertNotIn("\n\n", notes)
        self.assertEqual(notes.count("•"), len(latest["highlights"]))

    def test_a_missing_translation_is_refused(self):
        entries = copy.deepcopy(self.entries)
        entries[0]["highlights"][0]["title"]["en"] = ""
        self.assertTrue(updates.problems(entries))

    def test_an_unknown_platform_on_a_line_is_refused(self):
        for platforms in (["mac"], []):
            entries = copy.deepcopy(self.entries)
            entries[0]["highlights"][0]["platforms"] = platforms
            self.assertTrue(updates.problems(entries), platforms)

    def test_two_entries_for_one_delivery_are_refused(self):
        self.assertTrue(updates.problems([self.entries[0], *self.entries]))


if __name__ == "__main__":
    unittest.main()
