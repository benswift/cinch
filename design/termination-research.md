# Preserving evidence for termination

Companion to [the termination design](termination.md). This is the working record for
the next rounds of implementation. The baseline is c39c7b751. Reproduce the misses
by dropping the relevant annotations in a temporary module and checking it with
Stage 3. Count rejected recursive components separately from annotated callers.

## Proof obligations and order of work

1. **Recursive helper results.** Infer conditional postconditions for tuple
   components and constructor fields. Start with the finite weak and strict
   subterm qualifiers over formals. Retain a conjecture only if every return
   establishes it assuming it for smaller evaluation derivations of recursive
   calls. This proves partial correctness independently of termination. Check
   termination of the helper and all calls as usual. In data/list, the second
   field of span is at most the input. In group-by that input is already the
   tail. Test aliases, changing parameter positions, opaque branches, rebuilt
   lists, empty results and returning the original argument. Follow
   [Liquid Types](https://goto.ucsd.edu/~rjhala/papers/liquid_types.pdf)
   for qualifier weakening and [the existing design](termination.md#2-infer-a-result-refinement-for-an-extracted-pattern-match)
   for the interface to size-change graphs.
2. **Arithmetic and primitive postconditions.** Use checked dependent result
   refinements where possible. A successful immutable array lookup implies
   an index bound on that particular array in that arm. The decreasing measure
   of prepend-reversed is length minus index. A saturated subtraction of a
   positive amount from positive fuel is strict in find-scc-path. Zero fuel,
   wrapping words, mismatched arrays, shadowed names and the failure arm
   must supply no such proof. For decimal use absolute value of a nonzero
   signed dividend and a divisor greater than one. For split-half and sort-by
   prove both length bounds under the two-element guard. For sconcat prove
   the pairwise compression bound. For repeat-prefix use positivity of the
   minimum and the remaining space. Keep signed countdowns such as int-pow10
   partial unless their domain is restricted. Follow [Vazou et al.](https://goto.ucsd.edu/~rjhala/papers/refinement_types_for_haskell.pdf)
   on well-founded metrics and keep the arithmetic obligations in the solver.
3. **Constructor-sensitive recursion.** Retain resolved constructor information
   on call edges. In logical.source-remember the synthetic PVar reaches a base
   arm. Check all nested calls, reject a reconstructed value reaching another
   recursive arm, and drop evidence for opaque dispatch. Start with a depth-one
   specialization of [Hyvernat](https://lmcs.episciences.org/1003). Preserve
   the size-change criterion on the remaining possible cycles.
4. **Aggregate measures.** Model the pending forest in collect-refs by the
   multiset of remaining trees. Replacing a tree by finitely many proper
   children decreases the [Dershowitz and Manna multiset order](https://doi.org/10.1145/359138.359142).
   For transpose and transpose-rows, removing a successful column decreases
   the sum of row lengths even when the row count stays constant. Reject
   reinsertion of the parent and returning unchanged rows. For sct-loop use
   unused insertion capacity plus pending length. For graph
   closure use unseen nodes followed by pending work. For settle use the
   finite set of missing facts, requeueing only on actual growth. See
   [finite saturation](termination.md#4-use-a-published-worklist-algorithm-for-finite-saturation).
   Exhaustion must remain a distinct outcome from convergence.

## Evidence and validation

Keep witnesses in the checker's environment keyed by resolved identities.
Instantiate at saturated calls and carry facts through aliases and existing
eliminators. No extra source destructuring, runtime pairs, fields, allocation
or ABI changes. Expose facts across module boundaries only via checked
contracts or the existing trusted primitive boundary. Keep callback descent
conditional on the existing visitor contracts. Never use an unresolved
conjecture as evidence of totality.

For each step, pair a positive fixture with mutations that invalidate just
one premise. Exercise the seed and self-hosted compiler, recheck affected
library and compiler modules, and retire proven redundant annotations.
Verify compiler layout, fixed point and Stage 3 tests. Record results below.

## Implementation log

### Local result facts, guarded operations, constructor dispatch and worklists

The self-hosted [result solver](../compiler/cinch/logical/results.cinch)
uses a column per *value* formal. Type openings carry no runtime positions.
The initial transfer discovers a common constructor or tuple shape. For a
recursive helper, initialize every field with all strict comparisons. Evaluate
returns under this hypothesis, substitute actual origins for formal columns
at saturated recursive calls, and intersect with the current candidate.
A field can lose strictness and then lose the comparison. The weight counts
strict as two and weak as one. Equal weight after intersection implies the
same qualifiers. Empty or unsupported results confer no evidence. The
hypothesis is local to this transfer and is never a call graph exemption.
A helper returning through an opaque call, or a mutually recursive helper,
still needs a richer summary.

The [arithmetic pass](../compiler/cinch/infer/termination/arith.cinch)
uses the foreign primitive identity as well as the base definition for
immutable array reads. The arm contributes a proposition. The measure
generator proposes the gap even if the body uses a wildcard payload.
The solver must prove the gap decreases under the actual branch conditions.
Saturated subtraction receives a weak edge, strengthened when both
operands are known positive.

[Call collection](../compiler/cinch/logical.cinch) specializes direct
self-calls to an unguarded base arm of an immediate single-clause case.
It collects every argument first. A prior arm for that constructor, a
catch-all or a payload test blocks this shortcut. These restrictions
keep the dispatch decision independent of subsequent matches.

For a pending list, one step may pop a node and put a sequence of its
matched children before the *same* tail. Order list values by the multiset
extension of the element order. This extends ordinary descent because a
nonempty list dominates its proper tail and each element. One concrete
common rank uses ordinal zero for empty lists, natural ranks for scalars,
one plus the maximum field rank for other constructors and the natural
sum of omega raised to each element rank for lists. Replacing the leading
element by any finite number of smaller ones strictly decreases this
rank. The compiler only needs binder identities, never ordinal arithmetic.
An element from an unrelated match, the original parent or the original
pending list is insufficient. Extending this to opaque children helpers
requires checked element provenance across module boundaries.

The first integrated self-hosted run accepted all five positive cases
and rejected the thirteen mutations in the structural induction and
branch witness tests. The polymorphic prefix test caught an initial
restriction to monomorphic helpers. Whole-module probes with the original
bodies reported redundant markers on prepend-reversed, source-remember,
find-scc-path and try-path-edges. The seed also diagnosed group-by.
The compiler sources share the variable-binding operation and use exact
subtraction under the positive fuel guard so the previous compiler can
still compile them. Tests retain the original proof challenges.

### Numeric measures and compiler migration

For the resolved signed division primitive, take the rank of an integer
to be its absolute value. Truncation toward zero makes a positive literal
divisor weakly decreasing. For strict descent require both a divisor of
at least two and evidence that the dividend is nonzero. This proves
`decimal` in data/big-decimal, including negative coefficients. Dividing
by one and recursing on zero are separate negative tests. The signed
countdown in that module still admits negative inputs.

The arithmetic pass used to recognize any binary function named
`saturating-sub`. Defining it locally to return its first argument made
an infinite loop pass. Both passes now require a resolved library operation
for that rule. A separate mutation replaces array lookup with a local
function that always succeeds.

The size of a qualifier set gives the result solver its own checked
termination argument. On every recursive call the new weight must be
strictly smaller. The transfer computes the next weight once. If a change
ever violates monotonicity the solver discards the summary.

The old self-hosted compiler still has to build these sources. The
literal checker and contract checker share natural exponentiation and
digit counting with signed boundary checks. The module resolver scans
waiting modules backwards into an accumulator in original order.
The code-pointer provenance walk subtracts one only after excluding
zero. Its failure at the explicit traversal limit remains observable.

### Length measures and finite graph closure

A `List` length now follows the same formal through a recursive call to
another clause or function. A newly constructed list cannot inherit the
length of its tail. A conversion from I64 to U64 preserves the mathematical
value if its argument is nonnegative. The byte-length contract supplies
this evidence in `repeat-prefix`. The two branches of the minimum establish
a positive step at most the remaining gap, which also proves the addition
cannot wrap. The source of the loop is unchanged.

The [size-change worklist](../compiler/cinch/core/sct.cinch) consumes a
potential equal to unused insertion capacity plus pending length.
For capacity C, count N and queue length Q this is C − N + Q. Initially
N = Q, including after seeding. A previously unseen graph increments
both N and Q. Duplicate insertion changes neither. Removing a graph
decrements Q alone. The bound is the existing graph limit, with no second
limit on the number of compositions. Check for an empty queue first.
A nonempty queue with zero potential would violate N ≤ C and fails closed.
The [native rung](../compiler/programs/Run.SizeChange.cinch) runs the actual
closure with 511 inputs plus one new composition, 512 unique inputs plus
a duplicate, a 513th graph produced by composition and a cyclic failure.

### Further proof obligations

| Case | Necessary evidence | Mutation the proof must refuse |
|---|---|---|
| `sort-by` | On `split-at n xs = (a,b)`, derive `length a = min(n,length xs)` and `length b = length xs - length a`. Instantiate with the midpoint after the two-cell guard. | Recursing on the full input at length one |
| `sconcat` | A round produces a spine of length at most `ceil(length xs / 2)`. Use a separate spine measure because the combined element may grow. | An arm that emits both inputs unchanged |
| `transpose` | On a successful peel, a nested tuple projection contains a strict multiset decrease. Each retained row is a tail of a distinct input row. | Returning the input rows on a successful peel |
| `transpose-rows` | The row mapper is weak on empty input and strict on nonempty input. Establish the latter at the call. | Using the weak empty-input result for strict descent |
| `collect-refs` | Carry verified element origins for the imported child enumerator through append to the exact pending tail. | An imported enumerator that includes the parent |
| `settle` | Rank by remaining facts in a finite universe, then by pending length. Check containment, strict growth on requeue and duplicate handling. | Requeueing work on an unchanged set |

These obligations include conditions on when a result may be used. An
unconditional weak comparison on a returned field alone cannot express
them. The multiset comparison and the spine measure must remain separate
unless there is a proof that every edge respects their common order.

### Audit checkpoints

Across the changed tree there are 18 fewer standalone top-level
`#[diverges]` lines relative to c39c7b751. The count in compiler/cinch
falls from 2,071 to 2,057 and in packages/stdlib from 1,614 to 1,610.
This measures annotations removed, including refactors for the previous
compiler. It does not measure distinct recursive components.

The four library bodies that lost their annotations are `group-by`,
`prepend-reversed`, `decimal` and `repeat-prefix`. The two relational
frontier walks, `collect-prov-ancestor-ids` and `collect-reachable-meta-nodes`,
also combine a fixed fuel argument on already visited nodes with a strictly
smaller pending tail. A new node consumes positive fuel and may grow the queue.

The regression set has nine positive cases and twenty negative mutations.
One pair saves an immutable array lookup in a local variable before
matching it. The seed stores a conditional proposition, invalidates it
on shadowing and follows the alias chain to propose the index gap.
The self-hosted compiler uses resolved local identities. Rebinding the
name to `Some i` must break the proof. Neither compiler may use this
bound on a failed lookup or on another array.

The unmodified `span` and `group-by` bodies now check together. Repeating
the original extracted-body experiment still rejects the two transpose
variants, `sort-by`, `sconcat` and `unfold`. The first four are proof gaps.
An unrestricted `unfold` callback can always return the same seed.

### Ordered matches and higher-order calls

Running the existing Stage 3 tests exposed two further misses. When a
literal arm for zero fails to match, subsequent arms can assume the
scrutinee differs from zero. A variable pattern in a later arm also
names that same value. A guard on the zero arm invalidates the first
deduction because the guard itself may have failed. The checker carries
these facts in the same environment for proposing and checking measures.

A call through the prelude's fold method can carry the same element
contract as a direct list fold. Resolve the instance and method slot,
then propagate descent to the callback's element parameter. It is the
first parameter for a right fold and the second for a left fold. The
accumulator can be the entire original tree. The three additional
[callback and branch fixtures](../seed/tests/cinch/sct_termination)
pair a left-fold traversal with recursion on the accumulator and a
guarded zero arm that admits a loop.

### Reproduction notes

Run the layout check and `python3 tooling/termination_model.py`, followed
by `tooling/module-build.sh --fixpoint` with the lane's builder and base,
and `tooling/bootstrap.sh --seed-stage3 auto -j 3 check`. The two builds
were verified sequentially on Linux with a 64 MiB process stack. All
461 module outputs matched, and the bootstrap produced identical Stage 2
and Stage 3 executable digests after convergence. Smoke tests, the
interface self-check and the changed-source probe passed. The native
`Run.SizeChange` program returned zero.

The Stage 3 rebuild checked all 461 modules with 474 cached objects.
It used 807.7 CPU seconds and peaked at 2.42 GiB, exceeding the stored
baseline values of 412.4 CPU seconds and 1.08 GiB.
The cache state and bootstrap path matter. These are whole-build
measurements and cannot establish the incremental cost of the new rules.
Keep the existing baseline for comparison.

Run `tooling/run-stage-targets.sh --stage 3` on `sct_termination`, then
on `termination_regressions` with each of the filters `structural_`,
`a_case_fallthrough` and `redundant_diverges`. All 13 size-change tests
and the 7, 1 and 1 filtered tests passed. The seed also passed the
focused tests covering the new fixtures. The 169-test regression target
was not run to completion. The final regression results cover the named
filters only.

The numeric helper migration was checked by comparing emitted IR with
the previous compiler. The literal-only rounding and signed-zero cases,
the subnormal boundary program and the implication lattice program
produced identical IR. The broader dependent-literal program still
failed to prove `NotNaN infinity64` on both compilers in the direct
emission probe.
