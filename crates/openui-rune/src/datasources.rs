//! Data provenance ("where did this come from", spec-adjacent host
//! helper; reference: lang-core `dataSources`): for every rendered
//! component and prop, which query statements it reads, the value
//! statements in between (`via`, with their formulas), and the
//! `$variables` used. A component written only inside a query's
//! arguments is listed though it does not render. Mutations and
//! actions are not sources. Ids are positions in this parse, not
//! stable keys. `None` when given a parse with no statements.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use openui_lang::library::Library;
use openui_lang::parse::{Parsed, Statement};
use openui_lang::value::{Call, Node};

/// Data provenance traced for a single component prop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PropSources {
    /// Query statement ids transitively read by this prop.
    pub queries: Vec<String>,
    /// Intermediate value statement ids (`via`) between queries/state and this prop.
    pub via: Vec<String>,
    /// Reactive `$variable` names read by this prop.
    pub state: Vec<String>,
    /// The argument as written.
    pub expr: String,
    /// Component ids written in it.
    pub components: Vec<String>,
}

/// Aggregated data provenance for one component instance and its props.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComponentSources {
    /// Query statement ids read across all props of this component.
    pub queries: Vec<String>,
    /// Intermediate value statement ids read across all props of this component.
    pub via: Vec<String>,
    /// Reactive `$variable` names read across all props of this component.
    pub state: Vec<String>,
    /// Per-prop provenance keyed by prop name.
    pub props: IndexMap<String, PropSources>,
}

/// Complete data-provenance graph for a parsed OpenUI Lang program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProgramSources {
    /// Per-component provenance keyed by positional component id.
    pub components: IndexMap<String, ComponentSources>,
    /// Statement text for each `via` name.
    pub formulas: IndexMap<String, String>,
}

#[derive(Default)]
struct Found {
    queries: HashSet<String>,
    via: HashSet<String>,
    state: HashSet<String>,
    components: HashSet<String>,
    leads: bool,
}
impl Found {
    fn is_empty(&self) -> bool {
        self.queries.is_empty()
            && self.via.is_empty()
            && self.state.is_empty()
            && self.components.is_empty()
    }
    fn absorb(&mut self, other: Found) {
        self.queries.extend(other.queries);
        self.via.extend(other.via);
        self.state.extend(other.state);
        self.components.extend(other.components);
        self.leads |= other.leads;
    }
}

/// `@Each` loop bindings: var -> the list node it iterates. Resolving
/// a var analyzes its list with that binding removed (outer bindings
/// still apply), matching the reference's lexical outer scope.
type Scope = Vec<(String, Node)>;

struct Walker<'a> {
    parsed: &'a Parsed,
    lib: &'a Library,
    components: IndexMap<String, ComponentSources>,
    counter: usize,
    /// Statements whose `follow` is complete; `None` while in progress
    /// (a cycle stops there, like the reference).
    reached: HashMap<String, Option<Found>>,
    /// Recursion guard for pathological statement chains (the
    /// reference returns null on stack overflow; we stop tracing).
    depth: usize,
}

/// Computes data provenance for all components in `parsed` using `lib`'s
/// parameter metadata. Returns `None` when `parsed` contains no statements.
pub fn data_sources(parsed: &Parsed, lib: &Library) -> Option<ProgramSources> {
    if parsed.statements.is_empty() {
        return None;
    }
    let mut w = Walker {
        parsed,
        lib,
        components: IndexMap::new(),
        counter: 0,
        reached: HashMap::new(),
        depth: 0,
    };
    let orphans: HashSet<&str> = parsed.orphans.iter().map(String::as_str).collect();
    for (name, stmt) in &parsed.statements {
        if orphans.contains(name.as_str()) {
            continue;
        }
        match stmt {
            Statement::Query { .. } | Statement::Mutation { .. } => continue,
            _ => {}
        }
        w.visit_statement(name, stmt.expr());
    }
    // Aliases (`card = other`) render other's component under `card`.
    for (name, stmt) in &parsed.statements {
        if orphans.contains(name.as_str()) {
            continue;
        }
        if let Node::Ref(target) = stmt.expr()
            && let Some(entry) = w.components.get(target).cloned()
        {
            w.components.insert(name.clone(), entry);
        }
    }
    w.deepen();
    let mut formulas: IndexMap<String, String> = IndexMap::new();
    for entry in w.components.values() {
        for name in &entry.via {
            if !formulas.contains_key(name)
                && let Some(stmt) = parsed.statements.get(name)
            {
                formulas.insert(name.clone(), openui_lang::serialize::node(stmt.expr(), lib));
            }
        }
    }
    Some(ProgramSources {
        components: w.components,
        formulas,
    })
}

impl<'a> Walker<'a> {
    fn is_component(&self, call: &Call) -> bool {
        self.lib.component(&call.name).is_some()
    }
    fn is_action(&self, call: &Call) -> bool {
        call.name == "Action"
            || self.lib.action(&call.name).is_some()
            || matches!(
                call.name.as_str(),
                "ToAssistant" | "OpenUrl" | "Set" | "Reset" | "Run"
            )
    }
    fn is_each(&self, call: &Call) -> bool {
        call.name == "Each"
    }

    /// Visit a statement root: its top component (if any) takes the
    /// statement's id; nested components take `{stmt}#{n}` ids.
    fn visit_statement(&mut self, name: &str, expr: &Node) {
        let scope: Scope = Vec::new();
        if let Node::Call(call) = expr
            && self.is_component(call)
        {
            self.add_component(call, name.to_string(), &scope);
            return;
        }
        // Non-component root (e.g. a value statement): analyze so nested
        // components register, discarding the value-level sources.
        let _ = self.analyze(expr, &scope, name);
    }

    fn add_component(&mut self, call: &Call, id: String, scope: &Scope) -> String {
        let param_names: Vec<String> = self
            .lib
            .component(&call.name)
            .map(|c| c.params.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default();
        let named: Vec<(String, Node)> = match &call.named {
            Some(n) => n.clone(),
            None => param_names
                .iter()
                .cloned()
                .zip(call.args.iter().cloned())
                .collect(),
        };
        let mut props: IndexMap<String, PropSources> = IndexMap::new();
        for (pname, arg) in &named {
            let found = self.analyze(arg, scope, &id);
            props.insert(
                pname.clone(),
                PropSources {
                    queries: sorted(found.queries),
                    via: sorted(found.via),
                    state: sorted(found.state),
                    expr: openui_lang::serialize::node(arg, self.lib),
                    components: sorted(found.components),
                },
            );
        }
        let union = |pick: &dyn Fn(&PropSources) -> &Vec<String>| -> Vec<String> {
            let mut seen: Vec<String> = Vec::new();
            for p in props.values() {
                for v in pick(p) {
                    if !seen.contains(v) {
                        seen.push(v.clone());
                    }
                }
            }
            seen
        };
        let entry = ComponentSources {
            queries: union(&|p| &p.queries),
            via: union(&|p| &p.via),
            state: union(&|p| &p.state),
            props,
        };
        self.components.insert(id.clone(), entry);
        id
    }

    fn analyze(&mut self, node: &Node, scope: &Scope, ctx: &str) -> Found {
        let mut out = Found::default();
        match node {
            Node::Call(call) => {
                if self.is_action(call) {
                    return out;
                }
                if self.is_each(call) && call.args.len() >= 3 {
                    let var = match &call.args[1] {
                        Node::Ref(n) | Node::Str(n) => Some(n.clone()),
                        _ => None,
                    };
                    out.absorb(self.analyze(&call.args[0], scope, ctx));
                    let inner: Scope = match &var {
                        Some(v) => {
                            let mut s = scope.clone();
                            s.push((v.clone(), call.args[0].clone()));
                            s
                        }
                        None => scope.clone(),
                    };
                    out.absorb(self.analyze(&call.args[2], &inner, ctx));
                    return out;
                }
                if self.is_component(call) {
                    self.counter += 1;
                    let id = format!("{ctx}#{}", self.counter);
                    let id = self.add_component(call, id, scope);
                    out.components.insert(id);
                    return out;
                }
                for a in &call.args {
                    out.absorb(self.analyze(a, scope, ctx));
                }
                if let Some(named) = &call.named {
                    for (_, a) in named {
                        out.absorb(self.analyze(a, scope, ctx));
                    }
                }
            }
            Node::List(items) => {
                for i in items {
                    out.absorb(self.analyze(i, scope, ctx));
                }
            }
            Node::Map(entries) => {
                for (_, v) in entries {
                    out.absorb(self.analyze(v, scope, ctx));
                }
            }
            Node::Bin(_, l, r) => {
                out.absorb(self.analyze(l, scope, ctx));
                out.absorb(self.analyze(r, scope, ctx));
            }
            Node::Not(x) | Node::Neg(x) => out.absorb(self.analyze(x, scope, ctx)),
            Node::Cond(c, t, e) => {
                out.absorb(self.analyze(c, scope, ctx));
                out.absorb(self.analyze(t, scope, ctx));
                out.absorb(self.analyze(e, scope, ctx));
            }
            Node::Member(o, _) => out.absorb(self.analyze(o, scope, ctx)),
            Node::Index(o, i) => {
                out.absorb(self.analyze(o, scope, ctx));
                out.absorb(self.analyze(i, scope, ctx));
            }
            Node::Assign(_, v) => out.absorb(self.analyze(v, scope, ctx)),
            Node::State(name) => {
                if self.parsed.state.contains_key(name) {
                    out.state.insert(name.clone());
                }
            }
            Node::Ref(name) => {
                if let Some(pos) = scope.iter().rposition(|(n, _)| n == name) {
                    let list = scope[pos].1.clone();
                    let outer: Scope = scope
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != pos)
                        .map(|(_, b)| b.clone())
                        .collect();
                    return self.analyze(&list, &outer, ctx);
                }
                if self.renders_component(name) {
                    out.components.insert(name.clone());
                    return out;
                }
                let from = self.follow(name, ctx);
                out.absorb(from);
            }
            Node::Result { name, mutation } => {
                if *mutation {
                    return out;
                }
                if self.renders_component(name) {
                    out.components.insert(name.clone());
                    return out;
                }
                let from = self.follow(name, ctx);
                out.absorb(from);
            }
            _ => {}
        }
        out
    }

    fn renders_component(&self, name: &str) -> bool {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut cur = name;
        loop {
            if !seen.insert(cur) {
                return false;
            }
            match self.parsed.statements.get(cur) {
                Some(Statement::Value { expr, .. }) => match expr {
                    Node::Call(c) => return self.is_component(c),
                    Node::Ref(other) => cur = other.as_str(),
                    _ => return false,
                },
                _ => return false,
            }
        }
    }

    fn follow(&mut self, name: &str, ctx: &str) -> Found {
        if self.depth > 256 {
            return Found::default();
        }
        self.depth += 1;
        let out = self.follow_inner(name, ctx);
        self.depth -= 1;
        out
    }

    fn follow_inner(&mut self, name: &str, ctx: &str) -> Found {
        if let Some(done) = self.reached.get(name) {
            return match done {
                Some(f) => Found {
                    queries: f.queries.clone(),
                    via: f.via.clone(),
                    state: f.state.clone(),
                    components: f.components.clone(),
                    leads: f.leads,
                },
                None => Found::default(),
            };
        }
        self.reached.insert(name.to_string(), None);
        let mut out = Found::default();
        let mut leads = false;
        match self.parsed.statements.get(name).cloned() {
            Some(Statement::Query { args, .. }) => {
                out.queries.insert(name.to_string());
                for a in args.iter().take(2) {
                    out.absorb(self.analyze(a, &Vec::new(), ctx));
                }
                leads = true;
            }
            Some(Statement::Mutation { .. }) => {}
            Some(stmt) => {
                let expr = stmt.expr().clone();
                let empty_scope: Scope = Vec::new();
                let f = self.analyze(&expr, &empty_scope, ctx);
                leads = f.leads;
                let nothing = f.is_empty();
                out.absorb(f);
                if leads || nothing {
                    out.via.insert(name.to_string());
                }
            }
            None => {}
        }
        out.leads = leads;
        self.reached.insert(
            name.to_string(),
            Some(Found {
                queries: out.queries.clone(),
                via: out.via.clone(),
                state: out.state.clone(),
                components: out.components.clone(),
                leads,
            }),
        );
        out
    }

    /// A component also shows what the components in its props read.
    fn deepen(&mut self) {
        for _ in 0..=self.components.len() {
            let mut changed = false;
            let ids: Vec<String> = self.components.keys().cloned().collect();
            for id in &ids {
                let children: Vec<String> = self
                    .components
                    .get(id)
                    .map(|e| {
                        e.props
                            .values()
                            .flat_map(|p| p.components.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                for child in children {
                    let (q, v, s) = match self.components.get(&child) {
                        Some(e) => (e.queries.clone(), e.via.clone(), e.state.clone()),
                        None => continue,
                    };
                    if let Some(entry) = self.components.get_mut(id) {
                        for x in q {
                            if !entry.queries.contains(&x) {
                                entry.queries.push(x);
                                changed = true;
                            }
                        }
                        for x in v {
                            if !entry.via.contains(&x) {
                                entry.via.push(x);
                                changed = true;
                            }
                        }
                        for x in s {
                            if !entry.state.contains(&x) {
                                entry.state.push(x);
                                changed = true;
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }
}

fn sorted(set: HashSet<String>) -> Vec<String> {
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort();
    v
}
