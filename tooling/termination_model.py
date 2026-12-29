"""Small executable models for design/termination.md. Run with Python 3, no dependencies.

Inputs are normalized constraints and finite functions, not Cinch source.
The positive and negative examples are regression checks, not soundness proofs.
"""
from itertools import product


def solve(unknowns, clauses):
    """Liquid Types, Fig. 5, restricted to finite propositional consequences.

    Each clause is (premise, result). premise(solution) returns all predicates
    entailed by that branch, supplied here by a small, explicit test oracle.
    """
    retained = {name: set(predicates) for name, predicates in unknowns.items()}
    while True:
        changed = False
        for premise, result in clauses:
            valid = retained[result] & premise(retained)
            if valid != retained[result]:
                retained[result] = valid
                changed = True
        if not changed:
            return retained


def check_refinements():
    # Relations after matching constructor fields against the parent.
    child = {"strict", "weak"}
    parent = {"weak"}
    for returns, expected in [
        ([child], child),                 # Some rest
        ([parent], parent),               # Some xs
        ([parent], parent),               # Some (Cons x rest)
        ([parent, child], parent),        # different branches
        ([child, set()], set()),          # one opaque return
        ([child, child], child),          # list elements x and y
        ([child, parent], parent),        # a list that also contains t
    ]:
        # Process the caller before its callee to exercise repeated weakening.
        clauses = [(lambda env: env["payload"], "argument")]
        clauses += [(lambda env, facts=facts: facts, "payload") for facts in returns]
        for order in (clauses, clauses[::-1]):
            sol = solve({"argument": child, "payload": child}, order)
            assert sol["argument"] == expected
    print("Refinement weakening passed for 7 cases in both clause orders")


def ci(state, rules, limit, choose=min):
    """Apt's CI algorithm. Each rule writes one coordinate of an immutable tuple.

    Each entry is (output, dependency set, update). The dependency set includes
    the output. The caller must establish total, inflationary, monotone updates.
    """
    pending = set(range(len(rules)))
    while pending:
        if limit == 0:
            return ("Exhausted",)
        limit -= 1
        i = choose(pending)
        pending.remove(i)
        out, _, update = rules[i]
        value = update(state)
        if value != state[out]:
            state = state[:out] + (value,) + state[out + 1:]
            pending.update(j for j, (_, deps, _) in enumerate(rules) if out in deps)
    return ("Converged", state)


def check_ci():
    # All monotone Boolean functions on two coordinates, represented as tables.
    inputs = list(product((0, 1), repeat=2))
    tables = [t for t in product((0, 1), repeat=4)
              if all(t[i] <= t[j] for i, x in enumerate(inputs)
                     for j, y in enumerate(inputs) if all(a <= b for a,b in zip(x,y)))]
    assert len(tables) == 6
    for pair in product(tables, repeat=2):
        def rule(i, table):
            changes = {j for j in range(2) if any(
                table[k] != table[k ^ (2 >> j)] for k in range(4))}
            return i, changes | {i}, lambda s: max(s[i], table[2*s[0] + s[1]])
        rules = [rule(i, t) for i, t in enumerate(pair)]
        # Independent oracle by enumeration of all common fixed points.
        fixed = [s for s in inputs if all(f(s) == s[i] for i, _, f in rules)]
        least = tuple(map(min, zip(*fixed)))
        assert least in fixed
        for choose in (min, max):
            assert ci((0, 0), rules, 6, choose) == ("Converged", least)
    print("CI matched exhaustive least fixed points for 36 systems in both orders")


def check_countdown():
    def run(n, limit):
        def step(s):
            x, = s
            return n if x is None else max(0, x - 1)
        return ci((None,), [(0, {0}, step)], limit)
    for n in (0, 1, 3, 65534, 65537):
        assert run(n, n+1) == ("Exhausted",)
        assert run(n, n+2) == run(n, n+3) == ("Converged", (0,))
    assert run(65537, 65536) == ("Exhausted",)
    print("Countdown completed exactly at n+2 steps for 5 seeds, including 65537")

    # Pre-mappability on the bare rule and the version that retains prior rows.
    def gamma(rows):
        return {min(rows)} if rows else set()
    def body(rows):
        return {3} | {x-1 for x in rows if x > 0}
    example = {0, 1}
    assert gamma(body(example)) == {0}
    assert gamma(body(gamma(example))) == {3}
    for bits in product((0, 1), repeat=4):
        rows = {x for x in range(4) if bits[x]}
        def grow(s):
            return s | body(s)
        assert gamma(grow(rows)) == gamma(grow(gamma(rows)))
    print("Bare rule failed PreM as expected. Accumulating rule passed all 16 subsets for n=3")


if __name__ == "__main__":
    check_refinements()
    check_ci()
    check_countdown()
