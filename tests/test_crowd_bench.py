from argparse import ArgumentTypeError
import gzip
import os
from pathlib import Path
import queue
import sys
import tempfile
import unittest

from tools.crowd_bench import (autosave_checkpoints, launch, meets_budget, region_windows, save_peaks,
                               spawn_moves, split_cpus, verify_autosave, verify_logout, worker_totals)


class CrowdBudget(unittest.TestCase):
    def test_mass_logout_counts_each_client_while_server_remains_live(self):
        from io import StringIO
        from types import SimpleNamespace

        server = SimpleNamespace(poll=lambda: None)
        bots = SimpleNamespace(stdin=StringIO(), wait=lambda **_: 0)
        events = queue.Queue()
        for player in (2, 0, 1):
            events.put(("server", f"[Server thread/INFO]: Bot{player} lost connection: Disconnected"))
        self.assertEqual(verify_logout(events, server, bots, 3)["players"], 3)
        self.assertEqual(bots.stdin.getvalue(), "stop\n")

    def test_autosave_checkpoints_keep_distinct_ordered_windows(self):
        self.assertEqual(autosave_checkpoints("105,405"), [105, 405])
        for value in ("0", "405,105", "105,105"):
            with self.assertRaisesRegex(ArgumentTypeError, "strictly increasing"):
                autosave_checkpoints(value)

    def test_autosave_excludes_stale_records_and_wrong_player_data(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "world" / "players"
            player = "ee2337bd-ef1b-3585-94ad-53fcd1977dd2"
            for kind in ("data", "stats", "advancements"):
                (root / kind).mkdir(parents=True)
            path = root / "data" / f"{player}.dat"
            tag = b"\x0a\x00\x00\x0b\x00\x04UUID\x00\x00\x00\x04"
            path.write_bytes(gzip.compress(tag + bytes.fromhex(player.replace("-", "")) + b"\x00"))
            for kind in ("stats", "advancements"):
                record = root / kind / f"{player}.json"
                record.write_text('{"DataVersion": 1}', encoding="ascii")
            start = path.stat().st_mtime_ns - 1_000_000_000
            end = record.stat().st_mtime_ns + 5_000_000_000
            self.assertEqual(verify_autosave(Path(work), 1, start, end)["files"], 3)
            os.utime(record, ns=(start - 2_000_000_000,) * 2)
            with self.assertRaisesRegex(RuntimeError, "No save"):
                verify_autosave(Path(work), 1, start, end)
            path.write_bytes(gzip.compress(tag + bytes(17)))
            with self.assertRaisesRegex(RuntimeError, "Wrong player"):
                verify_autosave(Path(work), 1, start, end)

    def test_save_peaks_include_warmup_and_keep_each_regions_highest(self):
        log = ["regions: spike region 7 phase save phase_ms 325.5 save_peak_ms 325.5",
               "Recording a performance report",
               "regions: spike region 7 phase guests phase_ms 35.1 save_peak_ms 9.5",
               "regions: spike region 8 phase packets phase_ms 27.1 save_peak_ms 18.2"]
        self.assertEqual(save_peaks(log), {"7": 325.5, "8": 18.2})

    @unittest.skipUnless(os.name == "nt", "Windows process priority")
    def test_server_priority_is_independent_of_local_bots(self):
        events = queue.Queue()
        probe = ("import ctypes; k = ctypes.windll.kernel32; "
                 "k.GetCurrentProcess.restype = ctypes.c_void_p; "
                 "k.GetPriorityClass.argtypes = [ctypes.c_void_p]; "
                 "print(k.GetPriorityClass(k.GetCurrentProcess()))")
        with tempfile.TemporaryDirectory() as work:
            for label, priority, expected in (("server", "below-normal", 0x4000),
                                              ("server", "normal", 0x20), ("bots", None, 0x40)):
                with launch([sys.executable, "-c", probe], Path(work), label, events,
                            cpus=None, priority=priority) as child:
                    while events.get(timeout=15)[1] is not None:
                        pass  # The bot reader also forwards stdout to the queue.
                    self.assertEqual(child.wait(timeout=15), 0)
                    self.assertEqual(int((Path(work) / (label + ".log")).read_text()), expected)

    def test_slow_ticks_and_backlog_account_for_every_miss(self):
        log = ["Recording a performance report", "Horizon: Saved",
               "regions: spike region 7 slow 2 late_only 3 peak_ms 72.800 lag_ms 0.900 cpu_ms 9.200 phase packets phase_ms 58.600",
               "regions: spike region 8 slow 0 late_only 1 peak_ms 34.000 lag_ms 18.000 cpu_ms -1.000 phase blocks phase_ms 16.000",
               "regions: completed per region {7: 200, 8: 200}",
               "regions: worker detail ticks 400 scheduled 400 missed 6",
               "regions: region ticks 400 (avg 12.0 p95 18.0 p99 24.7 max 72.8 ms)"]
        windows = region_windows(log)
        totals = worker_totals(windows, 2)
        self.assertEqual((totals["slow"], totals["late_only"], totals["missed"]), (2, 4, 6))
        self.assertEqual((totals["peak"]["region"], totals["peak"]["phase"]), ("7", "packets"))
        self.assertIsNone(windows[0]["spikes"]["8"]["cpu_ms"])
        with self.assertRaises(RuntimeError):
            region_windows(log[:3] + log[4:])

    def test_isolate_generator_within_the_allowed_set(self):
        self.assertEqual(split_cpus([2, 4, 5, 6], "6,4"), {"server": [2, 5], "bots": [4, 6]})
        for invalid in ("4,9", "2,4,5,6", ""):
            with self.assertRaises(ValueError):
                split_cpus([2, 4, 5, 6], invalid)

    def test_seed_areas_before_filling_them(self):
        area = 0
        online = [0] * 4
        moves = spawn_moves(1000, 4)
        for i in range(1000):
            area = moves.get(i, area)
            online[area] += 1
            if i == 59:
                self.assertEqual(online, [15] * 4)
        self.assertEqual(online, [250] * 4)
        self.assertEqual(spawn_moves(1000, 1), {})

    def test_require_the_whole_crowd_and_every_tick(self):
        profile = dict(min_players=1000, max_players=1000, seconds_sampled=59,
                       ticks=1200, mean_tps=20, min_tps=20, ticks_at_least_50ms=0)
        self.assertTrue(meets_budget(profile, 1000, 60))
        # A catch-up tick can preserve the average while hiding a pause.
        for field, value in (("min_players", 999), ("min_tps", 19),
                             ("ticks_at_least_50ms", 1), ("ticks", 1198),
                             ("seconds_sampled", 58)):
            with self.subTest(field=field):
                self.assertFalse(meets_budget({**profile, field: value}, 1000, 60))

    def test_a_slow_worker_fails_even_with_a_healthy_global_clock(self):
        healthy = ["regions: completed per region {1: 200, 2: 200, 3: 200, 4: 200}",
                   "regions: worker detail ticks 800 scheduled 800 missed 0",
                   "regions: region ticks 800 (avg 21.3 p95 35.0 p99 38.1 max 42.6 ms)"]
        log = ["Recording a performance report", *healthy, "Horizon: Saved", *healthy]
        profile = dict(min_players=1000, max_players=1000, seconds_sampled=10,
                       ticks=200, mean_tps=20, min_tps=20, ticks_at_least_50ms=0)
        self.assertTrue(meets_budget(profile, 1000, 10, 4, region_windows(log)))
        # A catching-up region must not compensate for another falling behind.
        uneven = log[:-3] + ["regions: completed per region {1: 190, 2: 210, 3: 200, 4: 200}", *log[-2:]]
        windows = region_windows(uneven)
        self.assertFalse(meets_budget(profile, 1000, 10, 4, windows))
        self.assertEqual(worker_totals(windows, 4)["approximate_tps_by_region"]["1"], 19.5)
        # A miss in the window containing the final tick must still count.
        log[-2] = "regions: worker detail ticks 800 scheduled 800 missed 1"
        self.assertFalse(meets_budget(profile, 1000, 10, 4, region_windows(log)))
        self.assertEqual(worker_totals(region_windows(log), 4),
                         dict(ticks=1600, missed=1, worst_ms=42.6, approximate_tps_per_area=20,
                              approximate_tps_by_region=dict.fromkeys("1234", 20)))
        with self.assertRaises(RuntimeError):
            region_windows(log[:-1])
