"""Tests for measure.py's figures. Run: python3 -m unittest discover -s scripts"""

import argparse
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).parent))
try:
    import measure
except (AttributeError, ValueError):  # no SC_CLK_TCK: not a Unix
    measure = None

RUN = argparse.Namespace(a=argparse.Namespace(load="loaded"))


@unittest.skipIf(measure is None, "the measurement runs on Linux")
class FiguresTest(unittest.TestCase):
    def test_a_missing_block_ends_the_run(self):
        whole = {4: 900, 5: 1000, 6: 1100, 7: 1200}
        measure.complete([whole, whole], 1, 7)
        # Before the window, and after the last block, nothing is asked for.
        measure.complete([{5: 1, 6: 1, 7: 1}, {**whole, 9: 1500}], 1, 7)
        for gap in ({5: 1, 7: 1}, {5: 1, 6: 1}):
            for nodes in ([gap, whole], [whole, {h: 1000 for h in gap}]):
                with self.assertRaises(SystemExit):
                    measure.complete(nodes, 1, 7)

    def test_figures_count_the_window_only(self):
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d)
            # a0 commits before the window, a3 after the last block; a line half written ends each.
            (out / "sent").write_text("a0 500 0\na1 1100 0\na2 1200 1\na3 1300 0\na4 14")
            (out / "node-1.txs").write_text("a0 1\na1 2\na2 3\nother 3\na3 4\na4 ")
            times = [{1: 900, 2: 1500, 3: 1700, 4: 11500}, {1: 900, 2: 1600, 3: 1800, 4: 11400}]
            self.assertEqual(measure.load_rate(RUN, out, 1, 11, times[1]), 0.2)
            pay = measure.load_payments(RUN, out, 1, 11, times, 3)
            self.assertEqual(pay["never_committed"], 1)
            self.assertEqual((pay["stored_keys"]["samples"], pay["first_sends"]["samples"]), (2, 2))
            self.assertEqual(pay["stored_keys"]["p50"], 500)


if __name__ == "__main__":
    unittest.main()
