# Compiler performance on the split compiler

The merge joins the performance history through `c01b89937` (including
the previously uncommitted parser changes) with `4c816d18e` on main.
The old benchmark numbers describe the pre-merge compiler. Rerun them
on matching snapshots before drawing performance conclusions.

| Performance commits | Resolution on the current compiler |
| --- | --- |
| `3b2d4a95f`, `807b9e032` | Keep main's batched product-call discovery, interned identifiers, shared staging owner and value-record calling convention. Borrow immutable staging inputs, reuse the rule tree's hole sets, retire terminal calls through reverse edges and exclude aggregate workers. |
| `57caf4fda`, `46f407efc` | Use the current binding and export indices and the existing HashMap object roots. Index allocation hints for the in-place and bounded analyses. Keep direct-name facts distinct from suffix matches and preserve first-bound order. Share alignment arithmetic across layout and lowering. |
| `fbb7bd1c9`, `a96e3a6e7` | Keep the current RuntimeIr value-layout index and field-path code. Exercise value and boxed records, standalone arrays and large offsets in the shared test corpus. |
| `a860282e3`, `16b0e60b4` | Retain historical measurements, adapt workloads to the current grammar and use the in-tree differential flamegraph viewer from PR #409. |
| `a00e24469` | Keep main's recursive scalar and mutual-cycle guards. Cache successful forwarding plans among siblings in the same definition walk. Never reuse a plan at another depth or under another ancestor set. |
| `a7c2bce6a`, `16f4d0d6b` | Keep the prepared type-family index (`74ed504ed`) and direct identity decoder (`8bfa02d30`). Decode each AD reference once and retain the calling-convention and malformed-identity tests. |
| `e0d6278cb`, `8e8940069`, `8b3092559`, `a73c5e983` | Keep the SIMD lexer, layout-aware token table and current header pass. Use the work-stealing pool for source bundles and large simple declaration blocks. Split after layout, avoiding speculative raw cuts through comments, strings and syntax islands. Keep the current bootstrap pins. |
| `6fcb83558` | Walk compact runtime masks directly and inline Linux worker heap access while retaining the generated-code sole-heap ABI. |
| `c01b89937` | Store the parser's declaration list directly in each module. Keep nested declaration spines, share short identifier spellings and measure tree release separately. |

The parser still returns a structured `Program`. The token columns and
the AST arena API on main do not place all syntax nodes in a disposable
arena. Sharing the module list removes a repeated conversion. It does
not eliminate the cost of dropping child nodes.

## Comparing parser snapshots

Use a built stage with its frozen inputs and pinned library available.
On a modular stage the benchmark reads the sources listed by
`modules.json`, compiles just the probe entry against the stage's
interface layers and links the corresponding object shards in build order.
Older stages use their `sources/` snapshot. Both runs must use the same
probe source and inputs.
The phase columns separate parsing, process CPU time and tree release.
The report compares module names and spans. Use the parser and contract
tests for declaration and recovery checks.

```sh
python3 tooling/bench_compiler_parsing.py --stage /path/to/main/stage3 \
    --workers 1 2 4 --samples 3 --phase-times --save-probe /tmp/main-parser
python3 tooling/bench_compiler_parsing.py --stage build/bootstrap/stage3 \
    --workers 1 2 4 --samples 3 --phase-times --baseline /tmp/main-parser
python3 tooling/bench_compiler_parsing.py --stage build/bootstrap/stage3 \
    --workers 1 4 --samples 1 --alloc-stats --baseline /tmp/main-parser
```

The allocation run enables runtime counting and leak checks separately
from timing. Counts cover the whole probe, including I/O and reporting.
`header_blocks` counts allocations with runtime headers, including blocks
freed before the parser returned. It does not count reference operations.

The pinned library and runtime are independent inputs to the ladder.
Use a matching local library artifact when measuring changes under
`packages/stdlib` or `seed/runtime`. Do not attribute those changes to a
build linked with the earlier pinned artifact.
