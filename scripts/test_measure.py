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

RUN = argparse.Namespace(a=argparse.Namespace(load="loaded"), blocks=range(2, 4))


@unittest.skipIf(measure is None, "the measurement runs on Linux")
class FiguresTest(unittest.TestCase):
    def test_a_missing_block_ends_the_run(self):
        whole = {4: 900, 5: 1000, 6: 1100, 7: 1200}
        # Before the window, and after its last block, nothing is asked for.
        measure.complete([{5: 1, 6: 1, 7: 1}, {**whole, 9: 1500}], range(5, 8))
        for gap in ({6: 1, 7: 1}, {5: 1, 7: 1}, {5: 1, 6: 1}):
            for nodes in ([gap, whole], [whole, gap]):
                with self.assertRaises(SystemExit):
                    measure.complete(nodes, range(5, 8))

    def test_the_window_starts_after_the_last_block_before_it(self):
        times = {3: 800, 4: 900, 5: 1000, 6: 1100, 7: 1200, 8: 1201}
        self.assertEqual(measure.window_blocks(times, 1, 1.2), range(5, 8))
        # Node 1 has no time for the first block inside: it stays in the range, for `complete`.
        del times[5]
        self.assertEqual(measure.window_blocks(times, 1, 1.2), range(5, 8))
        for none in ({5: 1000}, {4: 900}, {4: 900, 8: 1201}):
            with self.assertRaises(SystemExit):
                measure.window_blocks(none, 1, 1.2)

    def test_figures_count_the_window_only(self):
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d)
            # a0's block is before the window's, a3's after them; a line half written ends each.
            (out / "sent").write_text("a0 500 0\na1 1100 0\na2 1200 1\na3 1300 0\na4 14")
            (out / "node-1.txs").write_text("a0 1\na1 2\na2 3\nother 3\na3 4\na4 ")
            times = [{1: 900, 2: 1500, 3: 1700, 4: 11500}, {1: 900, 2: 1600, 3: 1800, 4: 11400}]
            self.assertEqual(measure.load_rate(RUN, out, 10), 0.2)
            pay = measure.load_payments(RUN, out, 1, 11, times)
            self.assertEqual(pay["never_committed"], 1)
            self.assertEqual((pay["stored_keys"]["samples"], pay["first_sends"]["samples"]), (2, 2))
            self.assertEqual(pay["stored_keys"]["p50"], 500)

    def test_disk_syncs_are_counted_by_source(self):
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d)
            (out / "node-0.syncs").write_text(
                "900000 5 data voter-ab-0\n1000000 1000 data voter-ab-0\n1100000 3000 data voter-ab-0\n"
                "1200000 2000 directory marshal-cache-cache-0-verified-key\n1300000 9 data store-wal")
            disk = measure.disk_syncs(out, 1, 1, 2, 2, 10)
            self.assertEqual((disk["per_block"], disk["per_payment"]), (1.5, 0.3))
            self.assertEqual(disk["by_source"][1],
                             {"source": "vote journal", "kind": "data", "per_block": 1.0, "mean_ms": 2.0})


if __name__ == "__main__":
    unittest.main()
