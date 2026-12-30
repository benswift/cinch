# Which callbacks can actually run?

This is the second implementation pass on [effect refinements](effect-refinements.md).
It extends the [first implementation](effect-refinement-implementation.md).
Programs keep their existing syntax, effect rows and calling conventions.
The result affects runtime divergence and shutdown diagnostics. It grants
no unfolding, optimization or resource management privileges.

## A counterexample to a single “calls f” flag

Consider the following definitions from the [application tests](../seed/tests/cinch/effect_refinements/higher_order.cinch).

```cinch
twice: (Bool -> Bool) -> Bool -> Bool
twice f x = f (f x)

pick: (Bool -> Bool) -> (Bool -> Bool) -> Bool -> Bool
pick p k x = if p x then k x else False
```

Assume `spin` loops. The argument to the **second** invocation matters.

| Expression | First result if it returns | Obligation |
|---|---|---|
| `twice (\b -> if b then b else spin b) True` | `True` | Neither call reaches `spin` |
| `twice (\b -> if b then False else spin b) True` | `False` | The second call enters `spin` |
| `pick (\b -> False) spin x` | `False` | The continuation is unreachable |
| `pick (\b -> let ignored = spin b in False) spin x` | `False` | Evaluation of the predicate itself reaches `spin` |

A conditional postcondition can exclude a continuation. Proving the
postcondition alone says nothing about whether the computation returns.
This is the useful part of the [Dijkstra monad analogy](https://doi.org/10.1145/3009837.3009878).
In a weakest-precondition semantics, sequencing passes the continuation's
requirements back through the first computation. Here the implementation
propagates a small set of possible values **forward** and checks demand
separately. It shares the use of restricted predicates with
[Liquid Types](https://doi.org/10.1145/1375581.1375602).
There is no general weakest-precondition generator, qualifier inference
or new SMT query. The finite approximation and deliberate loss of
precision follow the [abstract interpretation](https://doi.org/10.1145/512950.512973)
approach.

## Checking one candidate edge

1. Preserve all references for SCCs, logical opacity and the ordinary
   termination proof. Start at the unproved components and collect
   potentially affected callers once by reverse reachability.
2. For the runtime policy, ask whether one particular target can be used
   in each candidate body. Evaluate the application head and strict
   arguments. A lambda, a bound value or a function reference with a
   witnessed value parameter can defer work. Calling a nullary factory
   to construct a function can already loop.
3. For each relevant delayed actual, follow the callee under an environment
   of pairs `(origin, constructor)`. The first component identifies an
   original argument position, even after reordering or duplication.
   The second is a normal-return fact or unknown. Invoke a formal under
   the **original** closure environment with the supplied argument facts.
   Direct beta reduction also binds sibling arguments. A named target
   can lose its own edge only on a path of inert terms.
4. Unknown guards require both branches. Keep equal facts and weaken
   incompatible results to unknown. Returning the tracked formal,
   passing it into an unknown consumer or losing track of its origin
   preserves demand. A strict subexpression that already needs the target
   wins regardless of any subsequent result.
5. Imported references need this check too. An earlier implementation
   rooted every local definition that mentioned a diverging import.
   That made the import impossible to discharge, even when the contract
   was correct. Keep those references as roots for opacity and shutdown.
   For [runtime reachability](../compiler/cinch/infer/effects/reach.cinch)
   root only the callers that actually demand an imported target, and
   report only those targets. Retain all independent recursion and
   explicit effect roots. Propagate the result over the remaining edges.

The [Core interpreter](../compiler/cinch/infer/effects/summary.cinch)
projects local terms into the same positional language used by imported
contracts. It can also handle local lets. The [seed interpreter](../seed/src/check_invocation_summary.rs)
visits ECore directly and interprets imported rows with the same branch
and application operations. Unsupported local bodies get one conservative
structural traversal per memo entry. That traversal may use recognized
summaries. Another unsupported consumer retains demand.

### Bounding compilation work

The memo belongs to a single application query. This fixes the meaning
of every callback, the tracked position and the captured environment.
The key is the callee plus the vector of origins and constructor facts.
A symbol-only cache would reuse a safe answer at a second, unsafe call.
Checking the active path prevents recursive assumptions. The Core walk
uses the number of definitions and imported rules as a bound on a
simple call path. Exhaustion supplies no proof.

Two different failures require separate controls.

* In a shared call graph, restarting structural analysis at every caller
  of an unsupported leaf enumerated paths again. Resolve that leaf inside
  the memoized query and retain its answer.
* A small graph can still generate exponentially many **different**
  argument vectors. After 32 entries for one symbol, drop constructor
  facts for subsequent lookups. Keep each origin. After 64 entries, an
  uncached vector must retain the edge. Both numbers are precision and
  cost settings, with no bearing on the runtime. They bound the rows per
  symbol per query. They give no whole-program linear-time guarantee.

## Package contract

The optional export field now uses `cinch/invocation/2`. For example,
the [portable tests](../seed/tests/common/portable_effects.rs) check
the following row, where the numbers are zero-based formal positions.

```json
["Api.twice", [2, ["call", 0, [["call", 0, [["arg", 1]]]]]]]
```

The supported fragment covers positional variables, Boolean constructors,
integer literals, calls of formals, resolved global applications, `if`
and complete Boolean matches. The writer needs a single clause, one to
sixteen plain parameters, matching public arity, a resolved scheme and
a body within the grammar's depth limit of sixteen. A row is evidence of
a particular expression, never a promise that the expression terminates.
Delegates still need the target's evidence.

The [Core reader](../compiler/cinch/effect-contract.cinch) and
[seed reader](../seed/src/native_wire/effects.rs) replay known versions
over portable declarations. The tests repack changed arguments, arity,
conditions and call multiplicity with fresh outer hashes. They also
compare one combined source with a packaged provider and re-exporting
bridge, including an imported looping function both discarded and used.
Version 1 keeps its exact original projection. Missing and future
sections provide no proof. A wrapper outside the portable grammar can
therefore lose precision across a package boundary.

## Cancellation and blocking

For a request that is already pending, a fresh observation in the
current fiber selects its true continuation. A saved result from the
parent or an earlier call cannot discharge this requirement. Construct
the graph of pending calls, mark its cyclic components and unresolved
waits, then propagate failure over ordinary callers. Ordinary reachability
is needed because a request can arrive **after** an earlier false poll.
This avoids expanding each path through shared worker definitions.
See [Core progress](../compiler/cinch/infer/effects/progress.cinch) and
[seed progress](../seed/src/check_progress.rs).

A parent blocked in `joinAllOrCancel` cannot assume that its cancellation
already reached every child. A same-scope join can use closed finishing
children or a guaranteed failing member that triggers sibling cancellation.
The launched children still have to pass the shutdown check. A successful
sibling supplies no request. Constructing a failure with a looping payload
supplies no failure witness. An offloaded blocking operation and its
cancel hook run outside the waiting fiber, so polling there cannot prove
that the wait ends. Foreign waits, opaque handles and general handler
protocols remain conservative. These checks assume the existing scheduling
and cancellation semantics.

## Validation and cost

The comparison starts at `58f90787e` with the same packed library
interfaces for both compilers. Each graph uses a fresh process. Times
include loading interfaces. Each row gives the median of three process
CPU times in seconds, alternating which compiler ran first. All 24
processes returned the expected decision.

| Probe | Depth | Before | After |
|---|---:|---:|---:|
| Unbranched forwarding | 20 | 0.893 | 0.884 |
| Two branches sharing a callback callee | 20 | 5.969 | 0.598 |
| Shared callee with unsupported tuple match | 16 | 1.094 | 0.754 |
| Two branches sharing a worker callee | 16 | 4.620 | 0.545 |

The intermediate version that memoized successful cases alone still
took 26.8 CPU seconds on the unsupported leaf at depth 20. A separate
test with distinct Boolean vectors hit a 21-second wall timeout at
depth 12. With both fixes, all eight families at depths 4, 12, 16, 20,
24 and 32 met their expected decisions in Stage 2. At 32 the two
stress cases took 0.54 and 1.09 CPU seconds respectively. The mutation
that uses the callback only on the last branch was rejected at every
tested depth.
A nonresponsive worker must produce the shutdown diagnostic. A live
looping callback must produce the undeclared divergence diagnostic.
A timeout or an unrelated compiler error fails the probe.

```sh
python3 tooling/invocation-cost.py "$STAGE" "$BASE_CPK" --depths 4 12 16 20 24 32 --timeout 60
python3 tooling/invocation-cost.py "$BEFORE" "$BASE_CPK" --shapes chain diamond --depths 20
python3 tooling/invocation-cost.py "$BEFORE" "$BASE_CPK" --shapes opaque-diamond worker-diamond --depths 16
```

The previous compiler emitted 44 rules in 29 modules. Stage 3 emitted
572 rules in 177 of 468 modules. Canonical arrays grew from 3,289 to
109,759 bytes, excluding field names, framing and compression. A
separate replay of the seed writer on the compiler declarations
predicted the same row count and byte total. Duplicating the first
rule in each populated section failed replay in all 177 modules.
Many rows describe first-order delegates. The byte cost is real even
if the rule never discharges a divergence obligation.

### Repeated compilation of real modules

The [module benchmark](../tooling/invocation-modules.py) keeps two
single-threaded compiler processes alive. Give each the same baseline
source and the same ordered layers of checked dependencies. Alternate
which process goes first. Include the first request for each module,
including loading dependencies, and exclude process startup. The table
shows median process CPU seconds across five trials on Linux.

| Module | Before | After |
|---|---:|---:|
| `cinch/effect-contract` | 0.46 | 0.42 |
| `cinch/infer/effects/progress` | 6.84 | 6.90 |
| `cinch/infer/termination` | 11.25 | 11.24 |
| `cinch/load` | 4.09 | 4.45 |
| `cinch/infer/promoted` | 6.76 | 7.01 |
| `cinch/core/reduce` | 22.28 | 19.43 |

All 30 paired requests emitted identical IR. Total CPU was 276.26
seconds before and 269.61 after. Worker peak RSS was 646,904 and
647,240 KiB respectively. Per-request variation is substantial, including
a range of 17.87–28.24 seconds on the baseline reducer alone. The six
modules exercise large components and interface loading. They do not
establish a compiler-wide speedup.

```sh
python3 tooling/invocation-modules.py "$BASELINE_STAGE_DIR" "$STAGE" --revision 58f90787e
```

Cold checks were sensitive to interface selection. For example, on
the first v2 build, a fresh process checking the contract module
against the full preceding compiler interface bundle took a median
16.05 CPU seconds versus 13.19 before (four trials, one runtime
thread). With only its 81 transitive imports the same comparison was
1.12 versus 1.58 (six trials). Progress moved the other way, from
16.73 to 15.08 for the full bundle and 4.87 to 6.08 with its imports.
A preliminary attempt to check the revised termination module against
the older reachability signature failed on arity. The resident
comparison fixes the source at the matching baseline revision.

### Bootstrap

The first N−1 pass produced different package contents for v2. All
468 per-module IR hashes already agreed. The bootstrap driver's extra
convergence pass produced matching artifacts. After correcting imported
roots, the verified v2 compiler served as the next bootstrap seed.
The resulting Stage 2 and Stage 3 binaries, module manifests and
compiler packages were byte-identical. The binary SHA-256 was
`c96d2881d0911d8c369955c59ad2d56ba0048a8e50878dea128c3f66f3c75685`.

| Stage 3 | Modules compiled | Native objects compiled / reused | Wall seconds | CPU seconds | Peak RSS |
|---|---:|---:|---:|---:|---:|
| Prior pass | 467 | 0 / 480 | 521.0 | 1,095.1 | 2.40 GiB |
| First build with v2 | 468 | 221 / 260 | 1,149.1 | 1,552.2 | 2.39 GiB |
| With imported roots fixed | 468 | 0 / 481 | 755.8 | 1,281.7 | 2.43 GiB |

The first v2 build spent 129.42 wall seconds draining object results
and paused for 24 seconds to avoid exhausting memory during Rust
compilation. The final build reused every native object. It still used
17% more CPU than the prior pass. The builds overlapped different
tests and probes. The totals cannot isolate analysis overhead. CPU
and memory warnings against the existing 412.4-second and 1.08-GiB
baselines remain visible. No threshold was changed.

## Correctness checks

The fixed-point bootstrap ran the smoke tests on both stages, checked
the compiler entry with its emitted interfaces, and verified that an
edited source changed the rebuilt executable. The last of those checks
peaked at 2.87 GiB.

* All 15 [effect-refinement test groups](../seed/tests/effect_refinements.rs)
  passed on the seed and on Stage 3. This includes the negative cases
  for strict computation, different arguments at a shared call, an
  invoked imported callback, corrupted contracts, nested joins and
  offloaded work. The seed results combine focused runs. One project
  test initially hit the checkout guard when launched outside `seed`
  and passed when rerun from its package directory.
* Stage 3 also passed all 13 size-change termination tests and 11
  targeted termination regressions covering aggregate provenance,
  structural results and redundant annotations. The eight census
  tooling tests passed. These were targeted suites.
* All 25 pre-existing decisions in the [differential harness](../tooling/effect-refinements.py)
  agreed with the previous build. Twelve were accepted and thirteen
  rejected. Their combined process CPU time was 16.81 seconds, compared
  with 30.53 in the earlier recorded run, under different machine loads.
* The callback trace was exactly `xyxxxyxx` and the cleanup program
  returned 7 at both `-O0` and `-O2` with one and four threads.
  These eight observations cover specific schedules. The linker warned
  about target-triple override and text relocations in the library object.
* On the `stream`, `elements`, `short_circuit` and `demand` fixtures, Core
  and LLVM output were byte-identical to the previous compiler with
  the diagnostic policy line removed in both inputs. These fixtures
  have trivial entry points. The executed callback and cleanup checks
  above exercise actual behavior.

```sh
tooling/bootstrap.sh --seed-stage3 "$PRIOR_STAGE" -j 3 check
(cd seed && cargo test --offline --test effect_refinements)
tooling/run-stage-targets.sh --stage 3 effect_refinements sct_termination
for case in aggregate_ structural_ redundant_diverges
do
  tooling/run-stage-targets.sh --stage 3 --filter "$case" termination_regressions
done
python3 -B tooling/divergence-census-test.py
python3 tooling/effect-refinements.py "$STAGE" --interfaces "$BASE_CPK"
python3 tooling/effect-refinements.py "$STAGE" --interfaces "$BASE_CPK" --objects "$BASE_OBJECTS"
```

## Where the remaining precision is

The [baseline census](divergence-census.md) and its [ledger](divergence-census.tsv)
cover 3,663 annotations in 523 source files. Stage 3 explicitly rejected
63 library annotations in unchanged dependencies. Other checks blocked
a direct verdict on 313 library sites. Those categories overlap. None of
the library markers was removed in this pass. A cleanup should check
each defining package and its consumers in both frontends.

The next proof rule worth testing is a **conditional postcondition
for a Boolean helper**. On the final Stage 3 build, the controlled
`text/cookie.skip-digits` example from the census still needs an
explicit `i < len b` guard. The original `digit-at b i` already
implies this bound because the out-of-bounds sentinel is zero and
a digit must be at least 48. With the explicit guard and `i + 1`
the proof succeeds. Keeping the same index fails, as required.

Start with a checked implication on immutable arguments and the true
return branch. Instantiate it only at the exact call and preserve the
cost and obligations of evaluating the helper. Require negative tests
where the sentinel falls in the accepted range, the index changes
before use, or a previous call's return is reused for different
arguments. Reuse the termination checker's existing inequalities.
