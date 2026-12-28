#!/usr/bin/env python3
"""Measure throughput on 16 independent modules in a frozen compiler stage.

    ulimit -s 262144
    taskset -c 0-3 python3 tooling/bench_compiler_throughput.py --workers 1 2 3 4

Each worker is one resident server with a single job. Time includes dispatch,
IR and interface emission, and byte comparisons. It excludes server startup,
warmup, LLVM compilation and linking. Do not compare this to the latency of
a single module measured by bench_compiler_resident.py.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
from queue import Empty, Queue
import statistics
import tempfile
import time

from bench_compiler_scaling import positive
from bench_compiler_resident import measure, request, server, source_closure, stage_sources

MODULES = """cinch/body-scope cinch/cli/hierarchy cinch/core/total cinch/cxx/build
cinch/doc/cli cinch/exactprint/trivia cinch/lsp/core cinch/lsp/elab-info
cinch/lsp/tokens cinch/meta/graph cinch/query/compiler cinch/rel/residual
cinch/rel/stratify cinch/stage4/bv_dag cinch/stage4/rewrite cinch/stage4/x86_64""".split()


def timed_round(pool, handles, inputs):
    jobs = Queue()
    for data in inputs:
        jobs.put(data)

    def consume(handle):
        done = 0
        while True:
            try:
                data = jobs.get_nowait()
            except Empty:
                return done
            measure(handle, *data)
            done += 1

    start = time.monotonic_ns()
    count = sum(pool.map(consume, handles))
    elapsed = (time.monotonic_ns() - start) / 1e6
    if count != len(inputs):
        raise RuntimeError('incomplete batch')
    return elapsed


def benchmark(stage, workers, samples):
    count = max(workers)
    files = stage_sources(stage)
    selected = {name + '.cinch' for name in MODULES}
    for key in selected:
        closure = source_closure(files, key, files[key])
        if set(closure) & selected != {key}:
            raise RuntimeError(f'{key} depends on another selected module')
    times = {n: [] for n in workers}
    with tempfile.TemporaryDirectory() as work, ExitStack() as stack:
        batch = [request(stage, m, Path(work) / m) for m in MODULES]
        handles = [stack.enter_context(server(stage, stage / 'cinch', 1)) for _ in range(count)]
        pool = stack.enter_context(ThreadPoolExecutor(max_workers=count))
        # Warm the provider and all dependency layers in each process.
        for shift in range(count):
            def warm(i, shift=shift):
                for data in batch[(i + shift) % count::count]:
                    measure(handles[i], *data)
            list(pool.map(warm, range(count)))
        for i in range(samples):
            offset = (i // 2) % len(workers)
            order = workers[offset:] + workers[:offset]
            for n in reversed(order) if i % 2 else order:
                handles_shifted = handles[i % count:] + handles[:i % count]
                times[n].append(timed_round(pool, handles_shifted[:n], batch))
    print(f'{len(batch)} independent --serve-object modules, one job per server')
    for n, values in times.items():
        wall = statistics.median(values)
        print(f'servers={n} wall_ms={wall:.2f} modules_per_sec={len(batch)*1000/wall:.2f}'
              f' speedup={statistics.median(times[1])/wall:.2f}x trials_ms='
              + ','.join(f'{v:.2f}' for v in values))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", type=Path, default=Path("build/bootstrap/stage3"))
    parser.add_argument("--workers", type=positive, nargs="+", default=[1, 2, 3, 4])
    parser.add_argument("--samples", type=positive, default=5)
    args = parser.parse_args()
    if len(set(args.workers)) != len(args.workers) or 1 not in args.workers:
        parser.error("provide distinct worker counts including one as the baseline")
    if max(args.workers) > len(MODULES):
        parser.error("worker count exceeds the number of independent modules")
    benchmark(args.stage.resolve(strict=True), args.workers, args.samples)
