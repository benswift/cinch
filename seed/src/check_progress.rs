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
    waits: HashSet<String>,
    members: HashMap<GlobalId, &'a ECore>,
    closures: HashMap<LocalId, &'a ECore>,
}

impl Progress<'_> {
    fn blocked_call(&self, id: &GlobalId, path: &RequestPath) -> bool {
        let local = self.members.get(id);
        if local.is_none() && !self.may.contains(id.as_str()) {
            return self.waits.contains(id.as_str());
        }
        if path.active.contains(id) {
            return path.pending;
        }
        let Some(term) = local
            .copied()
            .or_else(|| self.checker.effect_bodies.get(id.as_str()).map(|d| &d.term))
        else {
            return true;
        };
        let mut next = RequestPath {
            pending: path.pending,
            active: path.active.clone(),
            observed: HashSet::new(),
        };
        next.active.push(id.clone());
        self.blocked(term, &next)
            || (!path.pending
                && self.blocked(
                    term,
                    &RequestPath {
                        pending: true,
                        active: vec![id.clone()],
                        observed: HashSet::new(),
                    },
                ))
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
                visit(test)
                    || visit(&yes.body)
                    || (!(path.pending && reads_request(test, path)) && visit(&no.body))
            }
            ECore::Case { scrut, alts } if path.pending && reads_request(scrut, path) => {
                visit(scrut)
                    || alts
                        .iter()
                        .any(|a| !matches!(&a.pat, CPat::Con { tag: 0, .. }) && visit(&a.body))
            }
            ECore::Global(id, _) => self.blocked_call(id, path),
            ECore::MkClos { fn_id, env } => self.blocked_call(fn_id, path) || env.iter().any(visit),
            ECore::Var(id) => self
                .closures
                .get(id)
                .is_some_and(|definition| match definition {
                    ECore::MkClos { fn_id, .. } => self.blocked_call(fn_id, path),
                    value => visit(value),
                }),
            ECore::Foreign(_)
            | ECore::Prim(PrimOp::Conc(ConcOp::RunBlocking | ConcOp::JoinN(_))) => true,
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
            || self.blocked(
                t,
                &RequestPath {
                    pending: true,
                    ..Default::default()
                },
            )
    }

    fn scope(&self, term: &ECore) -> bool {
        use crate::core::ConcOp;
        if !matches!(term, ECore::App(..)) {
            return false;
        }
        let (head, args) = result_head(term);
        match (head, args.as_slice()) {
            (ECore::Prim(PrimOp::Conc(ConcOp::WithBackground)), [child, _]) => self.task(child),
            (ECore::Prim(PrimOp::Conc(ConcOp::Spawn | ConcOp::Timeout)), [_, child]) => {
                self.task(child)
            }
            (ECore::Prim(PrimOp::Conc(ConcOp::Race)), [a, b]) => self.task(a) || self.task(b),
            _ => false,
        }
    }
}

// A finite scope may wait for tasks it just created. Each of those
// children has its own shutdown check. A borrowed or opaque handle
// provides no such evidence and could introduce a dependency cycle.
fn joins_children(t: &ECore, children: &HashMap<LocalId, LocalId>) -> bool {
    let ECore::App(f, args) = t else { return false };
    let ECore::Prim(PrimOp::Conc(crate::core::ConcOp::JoinN(n))) = action_term(f) else {
        return false;
    };
    let Some((scope, handles)) = args.split_first() else {
        return false;
    };
    let ECore::Var(scope) = action_term(scope) else {
        return false;
    };
    handles.len() == *n && handles.iter().all(|arg| {
        matches!(action_term(arg), ECore::Var(handle) if children.get(handle) == Some(scope))
    })
}

impl Checker {
    fn check_task_shutdown(&self) -> Result<()> {
        use crate::core::ConcOp;
        let (edges, may) = self.may_diverge();
        let mut progress = Progress {
            checker: self,
            may: &may,
            waits: HashSet::new(),
            members: HashMap::new(),
            closures: HashMap::new(),
        };
        let mut launches = Vec::new();
        for (name, d) in &self.effect_bodies {
            for (id, body) in &d.members {
                progress.members.insert(id.clone(), body);
            }
            for term in std::iter::once(&d.term).chain(d.members.iter().map(|(_, t)| t)) {
                let mut children = HashMap::new();
                let mut joins = 0usize;
                let mut verified = 0usize;
                ecore_walk(term, &mut |node| {
                    let ESeen::Node(t) = node else { return };
                    match t {
                        ECore::Let(id, rhs, _) => {
                            let (head, args) = result_head(action_term(rhs));
                            if let (ECore::Prim(PrimOp::Conc(ConcOp::Spawn)), [scope, _]) =
                                (head, args.as_slice())
                            {
                                if let ECore::Var(scope) = action_term(scope) {
                                    children.insert(*id, *scope);
                                }
                            }
                            // A closure created before the launch executes
                            // in the child. Never carry the parent's poll
                            // result across that boundary.
                            let value = action_term(rhs);
                            let closure = match value {
                                ECore::Global(..) | ECore::MkClos { .. } | ECore::Lam { .. } => {
                                    Some(value)
                                }
                                ECore::Var(v) => progress.closures.get(v).copied(),
                                ECore::App(..) if matches!(head, ECore::Prim(PrimOp::Delay)) => {
                                    Some(value)
                                }
                                _ => None,
                            };
                            if let Some(closure) = closure {
                                progress.closures.insert(*id, closure);
                            }
                        }
                        ECore::Prim(PrimOp::Conc(ConcOp::JoinN(_))) => joins += 1,
                        ECore::App(..) if joins_children(t, &children) => verified += 1,
                        ECore::Foreign(_) | ECore::Prim(PrimOp::Conc(ConcOp::RunBlocking)) => {
                            progress.waits.insert(name.clone());
                        }
                        ECore::App(..)
                            if matches!(
                                result_head(t).0,
                                ECore::Prim(PrimOp::Conc(
                                    ConcOp::Spawn
                                        | ConcOp::Timeout
                                        | ConcOp::WithBackground
                                        | ConcOp::Race
                                ))
                            ) =>
                        {
                            launches.push((name, t));
                        }
                        _ => {}
                    }
                });
                if verified != joins {
                    progress.waits.insert(name.clone());
                }
            }
        }
        if launches.is_empty() {
            return Ok(());
        }
        // A descent proof says nothing about wakeup of a foreign wait.
        loop {
            let before = progress.waits.len();
            for (_, caller, callees) in &edges {
                if callees.iter().any(|c| progress.waits.contains(c)) {
                    progress.waits.insert(caller.clone());
                }
            }
            if progress.waits.len() == before {
                break;
            }
        }
        let bad = launches
            .into_iter()
            .filter_map(|(name, term)| progress.scope(term).then_some(name));
        if let Some(name) = bad.min() {
            return Err(Error::plain(format!(
                "E-TASK-SHUTDOWN: cannot prove task shutdown in cancellable scope in `{name}`. A pending request may reach a cycle or an unverified wait. Return or finish cleanup when this task's poll-cancel returns true. Discarding the result only yields control."
            )));
        }
        Ok(())
    }
}
