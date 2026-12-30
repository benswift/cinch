"""Reproduce the differential probes with a source seed or a packed Stage 3.

Each row runs in its own process. Pass --record for historical compilers.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

CORPUS = Path(__file__).resolve().parents[1] / 'seed/tests/cinch/effect_refinements'
CALLS = {
    'ignore': ('ignore spin 0', True),
    'strict': ('ignore spin (spin 1 1)', False),
    'empty': ('list/foldl spin 0 Nil', True),
    'unknown': ('list/foldl spin 0 xs', False),
    'forward-empty': ('forward spin Nil', True),
    'forward': ('forward spin xs', False),
    'total': ('forward plus xs', True),
    'lambda': ('(\\f -> 0) spin', True),
    'unused': ('let unused = spin in 0', True),
}
WORKERS = {
    'exit': ('if POLL () then 0 else worker n', True),
    'discard': ('do\n  _ <- POLL ()\n  worker n', False),
    'both': ('if POLL () then worker n else worker n', False),
    'absent': ('worker n', False),
}


def run(args, name, body):
    stage = bool(args.interfaces)
    template = 'worker' if name in WORKERS else 'callback'
    source = (CORPUS / (template + '.cinch')).read_text().replace('BODY', body)
    source = source.replace('POLL', 'pollCancel' if stage else 'poll-cancel')
    source = source.replace('ROW', '[Async r, Cancel r, IO r]' if stage else '[IO r]')
    with tempfile.TemporaryDirectory() as t:
        path = Path(t) / 'Main.cinch'
        path.write_text(source)
        cmd = [args.compiler.resolve()]
        if stage:
            cmd.extend(['--check-types', '--interfaces', args.interfaces.resolve(), path, 'out.ll'])
        else:
            cmd.extend(['check', path])
        start = time.monotonic()
        with (path.parent / 'output').open('w+') as out:
            with subprocess.Popen(cmd, cwd=t, stdout=out, stderr=out) as proc:
                while True:
                    pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
                    if pid:
                        proc.returncode = os.waitstatus_to_exitcode(status)
                        break
                    if time.monotonic() - start > 180:
                        proc.kill()
                        raise TimeoutError(name)
                    time.sleep(.005)
            out.seek(0)
            diag = Path(t) / 'out.ll.diagnostics'
            message = diag.read_text() if diag.exists() else out.read()
        return dict(case=name, frontend='stage' if stage else 'seed',
                    status=proc.returncode, elapsed=round(time.monotonic()-start, 3),
                    cpu=round(usage.ru_utime+usage.ru_stime, 3),
                    rss_kib=usage.ru_maxrss, diagnostic=message.strip()[:600])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('compiler', type=Path)
    parser.add_argument('--interfaces', type=Path)
    parser.add_argument('--record', action='store_true')
    parser.add_argument('--case', action='append')
    args = parser.parse_args()
    failed = []
    cases = {**CALLS, **WORKERS}
    for name in args.case or cases:
        body, expect = cases[name]
        report = run(args, name, body)
        print(json.dumps(report), flush=True)
        needle = 'shutdown' if name in WORKERS else 'undeclared-diverges'
        if expect != (report['status'] == 0) or (not expect and needle not in report['diagnostic']):
            failed.append(name)
    if failed and not args.record:
        raise SystemExit('unexpected decisions or diagnostics for ' + ', '.join(failed))


if __name__ == '__main__':
    main()
