import io
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import bench_compiler_scaling as bench


class MapTimeline(unittest.TestCase):
    def test_only_tag_calling_shards_and_keep_originals(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            shards = directory / "modules/cinch__infer__laws/objects.123"
            shards.mkdir(parents=True)
            plain, caller = shards / "plain.o", shards / "caller.o"
            plain.write_bytes(b"cinch_par_map_array_extra\0")
            caller.write_bytes(b"cinch_par_map_array\0")
            objects = [plain, caller]
            with patch.object(bench.subprocess, "run") as run:
                bench.tag_map_sites(objects, directory)
            self.assertEqual(objects, [plain, directory / "site-1.o"])
            run.assert_called_once_with([
                "objcopy", "--redefine-sym", "cinch_par_map_array=cinch_map_site_1",
                caller, objects[1],
            ], check=True)
            self.assertEqual((directory / "map-sites.h").read_text(),
                             'MAP_SITE(1, "cinch/infer/laws")\n')

    def test_separate_repeated_visits_and_final_gap(self):
        def sample(n):
            return [
                ("spec", str(n * 1000000), "0", "1000000", "2000000"),
                ("spec", "0", "0", "2000000", "3000000"),
                ("end", "4000000", "5000000", "0", "0"),
            ]

        with redirect_stdout(io.StringIO()) as out:
            bench.print_intervals([sample(3), sample(1), sample(9)])
        self.assertEqual(out.getvalue().splitlines(), [
            "    spec gap_ms=3.00 gap_cpu_ms=0.00 map_ms=1.00 map_cpu_ms=2.00",
            "    spec gap_ms=0.00 gap_cpu_ms=0.00 map_ms=2.00 map_cpu_ms=3.00",
            "    end gap_ms=4.00 gap_cpu_ms=5.00",
        ])

    def test_never_average_different_map_orders(self):
        a = ("infer", "1", "2", "3", "4")
        b = ("emit", "1", "2", "3", "4")
        with redirect_stdout(io.StringIO()) as out:
            bench.print_intervals([[a, b], [b, a]])
        self.assertIn("skipping interval medians", out.getvalue())
        self.assertNotIn("map_ms=", out.getvalue())
