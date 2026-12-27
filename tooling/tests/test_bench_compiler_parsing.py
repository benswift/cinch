import csv
import io
import json
import sys
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import bench_compiler_parsing as bench


class ParserStage(unittest.TestCase):
    def test_modular_snapshot_uses_only_manifest_sources_and_orders_shards(self):
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp)
            modules = {"cinch/parse": {"layer_sha256": "p"}, "cinch/ast": {"layer_sha256": "a"}}
            (stage / "modules.json").write_text(json.dumps({"modules": modules}))
            for name in [*modules, "Main", "obsolete"]:
                path = stage / "modules" / name.replace("/", "__") / (name + ".cinch")
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(name.encode())
            files = bench.stage_sources(stage)
            self.assertEqual(set(files), {"Main.cinch", "cinch/ast.cinch", "cinch/parse.cinch"})
            self.assertEqual(files["cinch/parse.cinch"], b"cinch/parse")
            objects = ["modules/Main/main.o", "modules/cinch__ast/objects.1/a.o",
                       "modules/cinch__ast/objects.1/b.o", "modules/cinch__parse/objects.1/c.o"]
            link = stage / "link-objects.json"
            link.write_text(json.dumps({"objects": objects}))
            layers, shards = bench.probe_layers(stage, files)
            self.assertEqual([layer["key"] for layer in layers], ["a", "p"])
            self.assertEqual(shards, [stage / name for name in objects[1:]])
            link.write_text(json.dumps({"objects": objects[:-1]}))
            with self.assertRaisesRegex(RuntimeError, "missing stage objects"):
                bench.probe_layers(stage, files)

    def test_legacy_snapshot(self):
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp)
            (stage / "sources/cinch").mkdir(parents=True)
            (stage / "sources/cinch/parse.cinch").write_bytes(b"parser")
            self.assertEqual(bench.stage_sources(stage), {"cinch/parse.cinch": b"parser"})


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
