"""Each SD identifier in docs/STOCK_DIVERGENCES.md names one entry (AGENTS.md 1.4)."""
import re
import unittest
from collections import Counter
from pathlib import Path

LEDGER = Path(__file__).resolve().parents[2] / "docs/STOCK_DIVERGENCES.md"
HEADING = re.compile(r"^#+[ \t]+SD-(\d+[a-z]?)\b", re.MULTILINE)


def _sort_key(sd_id):
    match = re.fullmatch(r"(\d+)([a-z]?)", sd_id)
    return (int(match.group(1)), match.group(2))


def duplicate_ids(text):
    ids = HEADING.findall(text)
    if not ids:
        raise ValueError("no SD-<id> headings found")
    canonical = [f"{num}{suffix}" for num, suffix in (_sort_key(sd_id) for sd_id in ids)]
    return sorted((sd_id for sd_id, count in Counter(canonical).items() if count > 1), key=_sort_key)


class StockDivergenceIds(unittest.TestCase):
    def test_ledger_ids_are_unique(self):
        duplicates = duplicate_ids(LEDGER.read_text(encoding="utf-8"))
        self.assertEqual(duplicates, [], "SD IDs used by more than one heading")

    def test_duplicates_are_found_in_both_heading_styles(self):
        colon, dash = "### SD-9001: a\n", "### SD-9001 \u2014 b\n"
        for text in (colon + colon, dash + dash, colon + dash):
            with self.subTest(text=text):
                self.assertEqual(duplicate_ids(text), ["9001"])
        self.assertEqual(duplicate_ids(colon + "### SD-900 \u2014 c\nSee SD-9001.\n"), [])

    def test_pr_number_suffix_ids_are_distinct_and_checked_for_duplicates(self):
        distinct = "### SD-2875: a\n### SD-2875b: b\n### SD-2875c \u2014 c\n"
        self.assertEqual(duplicate_ids(distinct), [])
        dup_suffix = "### SD-2875b: a\n### SD-2875b \u2014 b\n"
        self.assertEqual(duplicate_ids(dup_suffix), ["2875b"])

    def test_leading_zero_variants_are_reported_as_duplicates(self):
        self.assertEqual(duplicate_ids("### SD-12: a\n### SD-012 \u2014 b\n"), ["12"])
        self.assertEqual(duplicate_ids("### SD-2875b: a\n### SD-02875b \u2014 b\n"), ["2875b"])

    def test_a_ledger_without_headings_is_refused(self):
        for text in ("", "SD-9001: not a heading\n"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                duplicate_ids(text)


if __name__ == "__main__":
    unittest.main()
