// Structural postconditions for a checked local helper. The seed retains
// formal positions, never the transient local IDs of an earlier definition.
type FieldOrigin = Option<(usize, bool)>;

#[derive(Clone)]
enum ResultFacts {
    Nullary,
    Fields(usize, Vec<FieldOrigin>),
    Elements(FieldOrigin),
}

fn common_field(a: FieldOrigin, b: FieldOrigin) -> FieldOrigin {
    match (a, b) {
        (Some((i, s)), Some((j, t))) if i == j => Some((i, s && t)),
        _ => None,
    }
}

impl ResultFacts {
    fn meet(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Nullary, r) | (r, Self::Nullary) => Some(r),
            (Self::Fields(a, xs), Self::Fields(b, ys)) if a == b && xs.len() == ys.len() => {
                let fields = xs.into_iter().zip(ys).map(|(x, y)| common_field(x, y));
                Some(Self::Fields(a, fields.collect()))
            }
            (Self::Elements(x), Self::Elements(y)) => Some(Self::Elements(common_field(x, y))),
            _ => None,
        }
    }
}

fn result_term(mut term: &ECore) -> &ECore {
    while let ECore::At(_, inner) | ECore::WithRepr { body: inner, .. } | ECore::LitFold { body: inner, .. } = term {
        term = inner;
    }
    term
}

fn result_var(term: &ECore) -> Option<LocalId> {
    match result_term(term) {
        ECore::Var(id) => Some(*id),
        _ => None,
    }
}

fn result_head(mut term: &ECore) -> (&ECore, Vec<&ECore>) {
    let mut args = Vec::new();
    while let ECore::App(f, xs) = result_term(term) {
        args.extend(xs.iter().rev());
        term = f;
    }
    args.reverse();
    (result_term(term), args)
}

impl Checker {
    // A literal can use a user-defined conversion. Only the standard
    // identity instance preserves facts about the raw list's elements.
    fn list_identity(&self, head: &ECore) -> bool {
        let ECore::DictProj(dict, 0, ..) = head else { return false };
        let instance = match result_term(dict) {
            ECore::InstDict(id, ..) => Some(*id),
            ECore::Hole(id) => self.wants.iter().find(|w| w.id == *id)
                .and_then(|want| self.live_dispatch(want)).map(|dispatch| dispatch.base_id),
            _ => None,
        };
        instance.is_some_and(|id| matches!(id.as_str(), "data/list.FromList_List" | "data/from-list.FromList_List"))
    }

    // All return arms weaken the same finite fact. No calls are unfolded
    // and no result depends on the termination of the function being proved.
    #[crate::grows_stack]
    fn result_facts(&self, body: &ECore, locals: &HashMap<LocalId, (usize, bool)>) -> Option<ResultFacts> {
        let origin = |t: &ECore| locals.get(&result_var(t)?).copied();
        match result_term(body) {
            ECore::Let(id, rhs, body) => {
                let mut next = locals.clone();
                if let Some(o) = origin(rhs) {
                    next.insert(*id, o);
                }
                self.result_facts(body, &next)
            }
            ECore::If(_, yes, no) => self.result_facts(&yes.body, locals)?.meet(self.result_facts(&no.body, locals)?),
            ECore::Case { scrut, alts } => {
                let parent = origin(scrut);
                let mut facts = ResultFacts::Nullary;
                for alt in alts {
                    let mut next = locals.clone();
                    match (&alt.pat, parent) {
                        (CPat::Con { fields, .. }, Some((i, _))) => {
                            next.extend(fields.iter().map(|field| (*field, (i, true))));
                        }
                        (CPat::Var(id, _), Some(o)) => { next.insert(*id, o); }
                        _ => {}
                    }
                    facts = facts.meet(self.result_facts(&alt.body, &next)?)?;
                }
                Some(facts)
            }
            term => {
                let (head, args) = result_head(term);
                if args.len() == 1 && self.list_identity(head) {
                    return self.result_facts(args[0], locals);
                }
                let ECore::Ctor(gid, _) = head else { return None };
                let (module, ctor) = gid.parts()?;
                let value = self.qualified.get(&(module.to_owned(), ctor.to_owned()))?;
                let ValueKind::Ctor { tag, runtime_arity, .. } = &value.kind else { return None };
                let fields = args.get(args.len().checked_sub(*runtime_arity)?..)?;
                match fields {
                    [] => Some(ResultFacts::Nullary),
                    [x, xs] if gid.symbol() == "data/core.Cons" =>
                        ResultFacts::Elements(origin(x)).meet(self.result_facts(xs, locals)?),
                    _ => Some(ResultFacts::Fields(*tag, fields.iter().map(|arg| origin(arg)).collect())),
                }
            }
        }
    }

    fn result_application<'a>(&self, term: &'a ECore) -> Option<(&ResultFacts, Vec<&'a ECore>)> {
        let (head, args) = result_head(term);
        let ECore::Global(id, _) = head else { return None };
        if id.parts()?.0 != self.current_module.as_str() {
            return None;
        }
        let (arity, summary) = self.structural_results.get(id)?;
        (args.len() == *arity).then_some((summary, args))
    }
}
