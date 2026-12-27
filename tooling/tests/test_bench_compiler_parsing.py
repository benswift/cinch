import csv
import io
import sys
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import bench_compiler_parsing as bench


class ParserTimings(unittest.TestCase):
    def measure(self, phases, timed_probe="new", teardown_probe="new"):
        def run(command, *, cwd, **kwargs):
            (cwd / "result.txt").write_text("M 0 15 1\n")
            if command == [timed_probe]:
                (cwd / "parse-ns.txt").write_text("125000000")
            if command == [teardown_probe]:
                (cwd / "teardown-ns.txt").write_text("10000000")

        out = io.StringIO()
        args = Namespace(workers=[1], samples=2, phase_times=phases)
        probes = [("baseline", "old"), ("current", "new")]
        with tempfile.TemporaryDirectory() as tmp, patch.object(bench.subprocess, "run", run):
            bench.measure(Path(tmp), args, probes, "test", b"module M where\n", csv.writer(out))
        return list(csv.reader(io.StringIO(out.getvalue())))

    def test_alternating_order_never_reuses_a_timestamp_for_an_old_probe(self):
        rows = self.measure(True)
        self.assertEqual([r[7] for r in rows], ["", "0.125000", "0.125000", ""])
        self.assertTrue(all(float(r[8]) >= 0 for r in rows))
        self.assertEqual([r[9] for r in rows], ["", "0.010000", "0.010000", ""])

    def test_missing_current_teardown_cannot_borrow_the_baseline_time(self):
        with self.assertRaisesRegex(RuntimeError, "teardown"):
            self.measure(True, teardown_probe="old")

    def test_missing_current_timestamp_cannot_borrow_the_baseline_time(self):
        with self.assertRaisesRegex(RuntimeError, "current probe"):
            self.measure(True, timed_probe="old")

    def test_default_csv_shape_is_unchanged(self):
        self.assertTrue(all(len(r) == 7 for r in self.measure(False)))
