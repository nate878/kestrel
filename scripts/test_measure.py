"""Tests for measure.py's figures. Run: python3 -m unittest discover -s scripts"""

import argparse
import pathlib
import shutil
import subprocess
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
        # Nor for the last one.
        del times[7]
        self.assertEqual(measure.window_blocks(times, 1, 1.2), range(5, 8))
        for none in ({5: 1000, 6: 1300}, {4: 900}, {4: 900, 5: 1000}, {4: 900, 5: 1201}):
            with self.assertRaises(SystemExit):
                measure.window_blocks(none, 1, 1.2)

    def test_figures_count_the_window_only(self):
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d)
            # a0's block is before the window's, a3's after them; a line half written ends each.
            (out / "sent").write_text("a0 500 0\na1 1100 0\na2 1200 1\na3 1300 0\na4 14")
            (out / "node-1.txs").write_text("a0 1\na1 2\na2 3\nother 3\na3 4\na4 ")
            times = [{1: 900, 2: 1500, 3: 1700, 4: 11500}, {1: 900, 2: 1600, 3: 1800, 4: 11400}]
            self.assertEqual(measure.load_committed(RUN, out), 2)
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

    def test_a_plan_that_changes_nothing_ends_the_run(self):
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d)
            (out / "node-0.syncs").write_text("1000000 5 data store-wal\n1000001 7 root store-wal\n")
            (out / "node-1.syncs").write_text("900000 5 data store-wal\n1000001 7 root store-wal\n")
            measure.planned(out, 2, "", 1, 2)
            measure.planned(out, 1, "data store=0,root store-wal=2", 1, 2)
            # No such label, one an earlier item takes, and none inside node 1's window.
            for nodes, plan in ((1, "store-wal=0"), (1, "data store=0,data store-wal=2"), (2, "data store=0")):
                with self.assertRaises(SystemExit):
                    measure.planned(out, nodes, plan, 1, 2)
            self.assertEqual(measure.drive_times(out), [5, 7])
            self.assertEqual((out / "sync-times").read_text(), "5 data\n7 root\n")

    @unittest.skipUnless(shutil.which("gcc") and sys.platform == "linux", "builds the shim")
    def test_the_shim_names_and_delays_each_kind(self):
        source = pathlib.Path(__file__).parent / "measure" / "syncshim.c"
        steps = ("import os,sys; d=sys.argv[1]\n"
                 "for p in (d+'/node-0/store-wal', d+'/node-0'): os.fsync(os.open(p, os.O_RDONLY))\n"
                 "f=os.open(d+'/node-0/store-wal/1', os.O_RDWR|os.O_CREAT); os.fsync(f); os.fdatasync(f)\n"
                 "os.pwritev(f, [b'x'], 0, os.RWF_DSYNC); os.pwritev(f, [b'x'], 0, 0)\n")
        with tempfile.TemporaryDirectory() as d:
            out = pathlib.Path(d)
            (out / "node-0" / "store-wal").mkdir(parents=True)
            subprocess.run(["gcc", "-O2", "-shared", "-fPIC", "-o", out / "shim.so", source, "-ldl"], check=True)
            (out / "times").write_text("1000 directory\n2000 root\n3000 header\n4000 data\n5000 write\n9000 write\n")
            env = {"LD_PRELOAD": str(out / "shim.so"), "SYNC_TIMES": str(out / "times"),
                   "SYNC_TRACE": str(out / "trace")}

            def run(**more):
                (out / "trace").unlink(missing_ok=True)
                code = subprocess.run([sys.executable, "-c", steps, d], env={**env, **more}).returncode
                return code, [(l[2], l[3], int(l[1]) // 1000) for l in measure.rows(out / "trace")] if not code else None

            wal = [("directory", "store-wal", 1), ("root", "store-wal", 2), ("header", "store-wal", 3),
                   ("data", "store-wal", 4), ("write", "store-wal", 5)]
            self.assertEqual(run(), (0, wal))
            changed = [*wal[:3], ("data", "store-wal", 0), ("write", "store-wal", 9)]
            self.assertEqual(run(SYNC_PLAN="data store-wal=0,write store=2"), (0, changed))
            for bad in ("data store-wal", "data store-wal=0,", "data store-wal=1x", "data store-wal=100", "data store-wal=-1"):
                self.assertEqual(run(SYNC_PLAN=bad), (96, None))
            whole = (out / "times").read_text()
            for bad in ("5", "5 data", "-5 data\n", "5x data\n", "999999999 data\n", "5 disk\n"):
                (out / "times").write_text(whole + bad)
                self.assertEqual(run(), (98, None), bad)

    @unittest.skipUnless(sys.platform == "linux", "runs the script")
    def test_arguments_that_would_measure_something_else_are_refused(self):
        script = pathlib.Path(__file__).parent / "measure.py"
        for bad in (["--plan", "data store=0"], ["--sync-times", "t", "--drive"], ["--sync-times", "t", "--slow", "0"]):
            with tempfile.TemporaryDirectory() as d:
                done = subprocess.run([sys.executable, script, pathlib.Path(d) / "out", *bad], capture_output=True, text=True)
                self.assertEqual((done.returncode, (pathlib.Path(d) / "out").exists()), (2, False), done.stderr)


if __name__ == "__main__":
    unittest.main()
