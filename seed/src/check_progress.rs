// The same two control modes as cinch/infer/effects/progress. Polling a
// sibling is not observable here. PollCancel always reads the current
// fiber. A read before delivery is allowed to be false.
#[derive(Clone, Default)]
struct RequestPath {
    pending: bool,
    active: Vec<GlobalId>,
    observed: HashSet<LocalId>,
}

fn reads_request(t: &ECore, path: &RequestPath) -> bool {
    use crate::core::ConcOp;
    match result_head(action_term(t)) {
        (ECore::Prim(PrimOp::Conc(ConcOp::PollCancel)), args) => args.len() == 1,
        (ECore::Var(id), args) if args.is_empty() => path.observed.contains(id),
        _ => false,
    }
}

struct Progress<'a> {
    checker: &'a Checker,
    may: &'a HashSet<String>,
    members: HashMap<GlobalId, &'a ECore>,
    closures: HashMap<LocalId, GlobalId>,
}

impl Progress<'_> {
    fn blocked_call(&self, id: &GlobalId, path: &RequestPath) -> bool {
        let local = self.members.get(id);
        if local.is_none() && !self.may.contains(id.as_str()) { return false; }
        if path.active.contains(id) { return path.pending; }
        let Some(term) = local.copied().or_else(|| {
            self.checker.effect_bodies.get(id.as_str()).map(|d| &d.term)
        }) else { return true };
        let mut next = RequestPath {
            pending: path.pending,
            active: path.active.clone(),
            observed: HashSet::new(),
        };
        next.active.push(id.clone());
        self.blocked(term, &next) || (!path.pending && self.blocked(term, &RequestPath {
            pending: true, active: vec![id.clone()], observed: HashSet::new(),
        }))
    }

    #[crate::grows_stack]
    fn blocked(&self, t: &ECore, path: &RequestPath) -> bool {
        use crate::core::ConcOp;
        let visit = |v| self.blocked(v, path);
        match action_term(t) {
            ECore::Let(id, rhs, body) if path.pending && reads_request(rhs, path) => {
                let mut next = path.clone();
                next.observed.insert(*id);
                visit(rhs) || self.blocked(body, &next)
            }
            ECore::If(test, yes, no) => {
                visit(test) || visit(&yes.body) ||
                    (!(path.pending && reads_request(test, path)) && visit(&no.body))
            }
            ECore::Case { scrut, alts } if path.pending && reads_request(scrut, path) => {
                visit(scrut) || alts.iter().any(|a| {
                    !matches!(&a.pat, CPat::Con { tag: 0, .. }) && visit(&a.body)
                })
            }
            ECore::Global(id, _) => self.blocked_call(id, path),
            ECore::MkClos { fn_id, env } => self.blocked_call(fn_id, path) || env.iter().any(visit),
            ECore::Var(id) => self.closures.get(id).is_some_and(|g| self.blocked_call(g, path)),
            ECore::Foreign(_) | ECore::Prim(PrimOp::Conc(ConcOp::RunBlocking | ConcOp::JoinN(_))) => true,
            ECore::HandleEvidence { .. } if !path.active.is_empty() => true,
            other => {
                let mut blocked = false;
                ecore_each_child(other, &mut |child| blocked = blocked || visit(child));
                blocked
            }
        }
    }

    fn task(&self, t: &ECore) -> bool {
        self.blocked(t, &RequestPath::default())
            || self.blocked(t, &RequestPath { pending: true, ..Default::default() })
    }

    fn scope(&self, term: &ECore) -> bool {
        use crate::core::ConcOp;
        if !matches!(term, ECore::App(..)) { return false; }
        let (head, args) = result_head(term);
        match (head, args.as_slice()) {
            (ECore::Prim(PrimOp::Conc(ConcOp::WithBackground)), [child, _]) => self.task(child),
            (ECore::Prim(PrimOp::Conc(ConcOp::Spawn | ConcOp::Timeout)), [_, child]) => self.task(child),
            (ECore::Prim(PrimOp::Conc(ConcOp::Race)), [a, b]) => self.task(a) || self.task(b),
            _ => false,
        }
    }
}

impl Checker {
    fn check_task_shutdown(&self) -> Result<()> {
        let (_, may) = self.may_diverge();
        let mut progress = Progress {
            checker: self, may: &may, members: HashMap::new(), closures: HashMap::new(),
        };
        for d in self.effect_bodies.values().filter(|d| !d.members.is_empty()) {
            collect_local_units(&d.term, &mut progress.closures);
            for (id, body) in &d.members {
                progress.members.insert(id.clone(), body);
                collect_local_units(body, &mut progress.closures);
            }
        }
        let mut bad = Vec::new();
        for (name, d) in &self.effect_bodies {
            for term in std::iter::once(&d.term).chain(d.members.iter().map(|(_, t)| t)) {
                ecore_walk(term, &mut |node| {
                    if matches!(node, ESeen::Node(t) if progress.scope(t)) { bad.push(name); }
                });
            }
        }
        if let Some(name) = bad.into_iter().min() {
            return Err(Error::plain(format!(
                "E-TASK-SHUTDOWN: cannot prove task shutdown in cancellable scope in `{name}`. A pending request may reach a cycle or an unverified wait. Return or finish cleanup when this task's poll-cancel returns true. Discarding the result only yields control."
            )));
        }
        Ok(())
    }
}
