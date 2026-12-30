// Projection of checked ECore for runtime effects. Keep the unfiltered
// reference graph for logical opacity, SCCs and termination obligations.
#[derive(Clone)]
struct EffectBody {
    params: Vec<LocalId>,
    term: ECore,
    members: Vec<(GlobalId, ECore)>,
}

#[derive(Clone, Copy)]
enum Demand<'a> {
    Binding(&'a str),
    Formal(LocalId),
}

type Shapes = HashMap<LocalId, usize>;

fn action_term(mut t: &ECore) -> &ECore {
    while let ECore::EffCheck(value, _) = result_term(t) {
        t = value;
    }
    result_term(t)
}

impl Checker {
    // Resolve evidence while want IDs and supplied dictionaries still
    // refer to this body. Never mutate the tree used for code generation.
    fn effect_body(&self, params: &[LocalId], term: &ECore, members: &[(GlobalId, ECore)]) -> EffectBody {
        let mut term = term.clone();
        let mut pending = vec![&mut term];
        while let Some(node) = pending.pop() {
            if let ECore::DictProj(dict, slot, ..) = node {
                if matches!(action_term(dict), ECore::InstDict(..) | ECore::Var(_) | ECore::Hole(_)) {
                    if let Some(unit) = selected_concrete_method_unit(self, dict, *slot) {
                        *node = ECore::Global(unit, Vec::new());
                    }
                }
            }
            push_ecore_children(node, &mut pending);
        }
        EffectBody { params: params.to_vec(), term, members: members.to_vec() }
    }

    fn action_shape(&self, env: &Shapes, value: &ECore) -> Option<usize> {
        match action_term(value) {
            ECore::Var(id) => env.get(id).copied(),
            ECore::Ctor(id, _) => {
                let (m, n) = id.parts()?;
                let v = self.qualified.get(&(m.to_owned(), n.to_owned()))?;
                match &v.kind {
                    ValueKind::Ctor { tag, runtime_arity: 0, .. } => Some(*tag),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn latent_value(&self, value: &ECore) -> bool {
        match action_term(value) {
            ECore::Lam { .. } | ECore::Var(_) => true,
            ECore::Global(id, _) => self.effect_bodies.get(id.as_str()).is_some_and(|d| !d.params.is_empty()),
            _ => false,
        }
    }

    fn invokes(&self, caller: &str, callee: &str) -> bool {
        let Some(d) = self.effect_bodies.get(caller) else { return true };
        let mut found = false;
        let mut opaque = false;
        let mut record = |node| {
            if let ESeen::Node(ECore::Global(g, _)) = node {
                found |= g.as_str() == callee;
            }
        };
        ecore_walk(&d.term, &mut record);
        for (_, member) in &d.members {
            ecore_walk(member, &mut |node| {
                opaque |= matches!(node, ESeen::Node(ECore::Global(g, _)) if g.as_str() == callee);
            });
        }
        // An edge contributed by evidence or by a lifted unit outside
        // this projection is never discharged by absence.
        opaque || !found || self.needs_value(&d.term, Demand::Binding(callee), &Shapes::new(), &[caller])
    }

    #[crate::grows_stack]
    fn needs_value(&self, t: &ECore, target: Demand<'_>, env: &Shapes, active: &[&str]) -> bool {
        let visit = |v| self.needs_value(v, target, env, active);
        match action_term(t) {
            ECore::Global(id, _) => matches!(target, Demand::Binding(name) if id.as_str() == name),
            ECore::Var(id) => matches!(target, Demand::Formal(key) if *id == key),
            ECore::Let(id, rhs, body) => {
                let mut next = env.clone();
                if let Some(tag) = self.action_shape(env, rhs) { next.insert(*id, tag); }
                self.needs_value(body, target, &next, active)
                    || (visit(rhs) && (!self.latent_value(rhs)
                        || self.needs_value(body, Demand::Formal(*id), &next, active)))
            }
            ECore::Case { scrut, alts } => {
                let known = self.action_shape(env, scrut);
                visit(scrut) || alts.iter().any(|alt| {
                    let mut next = env.clone();
                    match (&alt.pat, known) {
                        (CPat::Con { tag, .. }, Some(i)) if *tag != i => return false,
                        (CPat::Var(id, _), Some(i)) => { next.insert(*id, i); }
                        _ => {}
                    }
                    self.needs_value(&alt.body, target, &next, active)
                })
            }
            ECore::App(..) => {
                let (head, args) = result_head(action_term(t));
                visit(head) || args.iter().enumerate().any(|(i, a)| {
                    visit(a) && (!self.latent_value(a) || self.formal_used(head, &args, i, env, active))
                })
            }
            other => {
                let mut found = false;
                ecore_each_child(other, &mut |c| found = found || visit(c));
                found
            }
        }
    }

    fn formal_used(&self, head: &ECore, args: &[&ECore], i: usize, env: &Shapes, active: &[&str]) -> bool {
        if let ECore::Lam { params, body } = action_term(head) {
            return params.get(i).is_none_or(|id| self.needs_value(body, Demand::Formal(*id), env, active));
        }
        let ECore::Global(id, _) = action_term(head) else { return true };
        let name = id.as_str();
        if matches!(name, "data/list.foldl" | "data/list.foldr" | "data/list.list-until"
            | "data/list.Foldable_List.foldl" | "data/list.Foldable_List.foldr"
            | "data/list.Foldable_List.fold-until") && i == 0 && args.len() == 3
            && self.action_shape(env, args[2]) == Some(0) {
            return false;
        }
        let Some(d) = self.effect_bodies.get(name) else { return true };
        if active.contains(&name) || !d.members.is_empty() || d.params.len() != args.len() {
            return true;
        }
        let next = d.params.iter().zip(args).filter_map(|(id, arg)| {
            Some((*id, self.action_shape(env, arg)?))
        }).collect();
        let mut path = active.to_vec();
        path.push(name);
        self.needs_value(&d.term, Demand::Formal(d.params[i]), &next, &path)
    }
}

fn selected_concrete_method_unit(checker: &Checker, dict: &ECore, slot: usize) -> Option<GlobalId> {
    let instance = match identity_let_value(dict) {
        ECore::InstDict(id, ..) => id.clone(),
        ECore::Var(local) => checker.supplied_dicts.get(local)?.instance()?.clone(),
        ECore::Hole(want_id) => {
            let want = checker.wants.iter().find(|w| w.id == *want_id)?.clone();
            if let Some(DictExpr::Binder(local)) = &want.solved {
                return checker
                    .supplied_dicts
                    .get(local)
                    .and_then(|a| a.instance())
                    .and_then(|inst| {
                        let info = checker.instance_header(inst)?;
                        let class = info.target.class.rsplit_once('.')?;
                        let sig = checker.qualified_sigs.get(&(class.0.to_string(), class.1.to_string()))?;
                        let (method, _) = sig.methods.get(slot)?;
                        Some(GlobalId::from_interned(format!("{}.{}.{method}", info.module, info.name).into()))
                    });
            }
            checker.live_dispatch(&want)?.base_id.clone()
        }
        _ => return None,
    };
    let info = checker.instance_header(&instance)?;
    let class = info.target.class.rsplit_once('.')?;
    let sig = checker.qualified_sigs.get(&(class.0.to_string(), class.1.to_string()))?;
    let (method, _) = sig.methods.get(slot)?;
    Some(GlobalId::from_interned(format!("{}.{}.{method}", info.module, info.name).into()))
}


impl Checker {
    // Refine only edges already known to reach a divergence root. Leave
    // conservative interface assertions and logical opacity intact.
    #[allow(clippy::type_complexity)]
    fn invocation_divergence(&self) -> (Vec<(&(String, String), String, Vec<String>)>, HashSet<String>) {
        let (mut edges, possible) = self.may_diverge();
        let mut may = possible.clone();
        for (_, caller, callees) in &mut edges {
            if !self.diverges_defs.contains(caller) && self.effect_bodies.contains_key(caller) {
                may.remove(caller);
            }
            callees.retain(|c| possible.contains(c) && self.invokes(caller, c));
        }
        loop {
            let before = may.len();
            for (_, caller, callees) in &edges {
                if !may.contains(caller) && callees.iter().any(|c| may.contains(c)) {
                    may.insert(caller.clone());
                }
            }
            if may.len() == before { break; }
        }
        (edges, may)
    }
}
