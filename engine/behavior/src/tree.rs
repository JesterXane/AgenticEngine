//! A built tree, checked once and shared by every entity of a kind, and its per-entity
//! [`BrainState`].

use core::fmt;
use core::fmt::Write as _;

use engine_core::hash::{hash3, to_unit_f64};
use engine_core::state_hash::{StateHash, StateHasher};

use crate::node::{Consideration, Curve, Node, unit};

/// What a node reports for a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Success,
    Failure,
    Running,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Status::Success => "success",
            Status::Failure => "failure",
            Status::Running => "running",
        }
    }

    fn code(self) -> u8 {
        match self {
            Status::Success => 1,
            Status::Failure => 2,
            Status::Running => 3,
        }
    }
}

impl StateHash for Status {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.code().hash_state(hasher);
    }
}

/// The game's read-only answers for one entity: conditions, and utility inputs (clamped to
/// `[0, 1]` by the tree). Usually a struct holding `(&entity, &state)`.
pub trait Context<C, K> {
    fn condition(&self, condition: &C) -> bool;
    fn input(&self, input: &K) -> f64;
}

/// What random nodes hash: a node's draw is `hash3(entity, step, node index, seed)`, so it
/// needs no state, and one entity's draws never depend on another's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dice {
    pub seed: u64,
    /// The entity's slot (`Handle::index`).
    pub entity: u32,
    /// The game's step number.
    pub step: u32,
}

/// A problem [`Tree::build`] found. `node` is the node's index in depth-first order, as
/// [`Tree::plan`] prints it.
#[derive(Clone, Debug, PartialEq)]
pub struct BuildError {
    pub node: u32,
    pub kind: BuildErrorKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BuildErrorKind {
    /// A sequence, selector, utility or random node with no children.
    EmptyComposite,
    /// A utility option with no considerations.
    NoConsiderations,
    /// A child that can never run: after a selector child that can't fail, after a sequence
    /// child that can't succeed, or an option or random child of weight 0.
    Unreachable { child: u32 },
    /// `repeat`, `cooldown` or `timeout` with a count of 0.
    ZeroCount,
    /// A weight or running bonus that is negative or not finite.
    BadWeight { value: f64 },
    /// A piecewise curve with no points, x not strictly increasing, or a value not finite.
    BadCurve,
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.node;
        match &self.kind {
            BuildErrorKind::EmptyComposite => write!(f, "node #{n} has no children"),
            BuildErrorKind::NoConsiderations => {
                write!(f, "node #{n} is a utility option with no considerations")
            }
            BuildErrorKind::Unreachable { child } => {
                write!(f, "node #{n}'s child #{child} can never run")
            }
            BuildErrorKind::ZeroCount => write!(f, "node #{n} has a count of 0"),
            BuildErrorKind::BadWeight { value } => {
                write!(
                    f,
                    "node #{n} has a weight or bonus of {value}, which must be finite and at least 0"
                )
            }
            BuildErrorKind::BadCurve => write!(
                f,
                "node #{n} has a piecewise curve that is empty, not strictly increasing in x, or not finite"
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct FlatOption<K> {
    weight: f64,
    considerations: Vec<Consideration<K>>,
    running_bonus: f64,
    child: u32,
}

#[derive(Clone, Debug, PartialEq)]
enum Flat<A, C, K> {
    Action(A),
    Condition(C),
    Sequence {
        memory: bool,
        children: Vec<u32>,
    },
    Selector {
        memory: bool,
        children: Vec<u32>,
    },
    Utility {
        options: Vec<FlatOption<K>>,
    },
    Random {
        children: Vec<u32>,
        weights: Vec<f64>,
    },
    Invert(u32),
    Succeed(u32),
    Repeat {
        times: u32,
        child: u32,
    },
    Cooldown {
        steps: u32,
        child: u32,
    },
    Timeout {
        steps: u32,
        child: u32,
    },
}

/// A checked tree, flattened in depth-first order. Immutable, so one tree serves every
/// entity of a kind; each entity keeps its own [`BrainState`].
#[derive(Clone, Debug, PartialEq)]
pub struct Tree<A, C, K> {
    nodes: Vec<Flat<A, C, K>>,
    depth: Vec<u32>,
}

/// Whether a node can ever succeed and ever fail.
#[derive(Clone, Copy)]
struct Can {
    succeed: bool,
    fail: bool,
}

impl<A, C, K> Tree<A, C, K> {
    /// Checks and flattens `root`, returning every problem found.
    pub fn build(root: Node<A, C, K>) -> Result<Self, Vec<BuildError>> {
        let mut tree = Tree {
            nodes: Vec::new(),
            depth: Vec::new(),
        };
        let mut errors = Vec::new();
        tree.flatten(root, 0, &mut errors);
        if errors.is_empty() {
            Ok(tree)
        } else {
            Err(errors)
        }
    }

    /// Adds `node` and its subtree; returns its index and what it can report.
    fn flatten(
        &mut self,
        node: Node<A, C, K>,
        depth: u32,
        errors: &mut Vec<BuildError>,
    ) -> (u32, Can) {
        let at = self.nodes.len() as u32;
        // A placeholder, replaced once the children have their indices.
        self.nodes.push(Flat::Invert(0));
        self.depth.push(depth);
        let err = |errors: &mut Vec<BuildError>, kind| errors.push(BuildError { node: at, kind });
        let both = Can {
            succeed: true,
            fail: true,
        };
        let (flat, can) = match node {
            Node::Action(a) => (Flat::Action(a), both),
            Node::Condition(c) => (Flat::Condition(c), both),
            Node::Sequence { memory, children } | Node::Selector { memory, children }
                if children.is_empty() =>
            {
                err(errors, BuildErrorKind::EmptyComposite);
                (
                    Flat::Sequence {
                        memory,
                        children: Vec::new(),
                    },
                    both,
                )
            }
            Node::Sequence { memory, children } => {
                let mut ids = Vec::new();
                let mut can = Can {
                    succeed: true,
                    fail: false,
                };
                let mut cut = false;
                for child in children {
                    let (id, c) = self.flatten(child, depth + 1, errors);
                    if cut {
                        err(errors, BuildErrorKind::Unreachable { child: id });
                    } else {
                        can.fail |= c.fail;
                        if !c.succeed {
                            can.succeed = false;
                            cut = true;
                        }
                    }
                    ids.push(id);
                }
                (
                    Flat::Sequence {
                        memory,
                        children: ids,
                    },
                    can,
                )
            }
            Node::Selector { memory, children } => {
                let mut ids = Vec::new();
                let mut can = Can {
                    succeed: false,
                    fail: true,
                };
                let mut cut = false;
                for child in children {
                    let (id, c) = self.flatten(child, depth + 1, errors);
                    if cut {
                        err(errors, BuildErrorKind::Unreachable { child: id });
                    } else {
                        can.succeed |= c.succeed;
                        if !c.fail {
                            can.fail = false;
                            cut = true;
                        }
                    }
                    ids.push(id);
                }
                (
                    Flat::Selector {
                        memory,
                        children: ids,
                    },
                    can,
                )
            }
            Node::Utility { options } => {
                if options.is_empty() {
                    err(errors, BuildErrorKind::EmptyComposite);
                }
                let mut flat = Vec::new();
                let mut can = Can {
                    succeed: false,
                    fail: true,
                };
                for o in options {
                    for value in [o.weight, o.running_bonus] {
                        if !(value.is_finite() && value >= 0.0) {
                            err(errors, BuildErrorKind::BadWeight { value });
                        }
                    }
                    if o.considerations.is_empty() {
                        err(errors, BuildErrorKind::NoConsiderations);
                    }
                    for c in &o.considerations {
                        if let Curve::Piecewise(points) = &c.curve
                            && !good_points(points)
                        {
                            err(errors, BuildErrorKind::BadCurve);
                        }
                    }
                    let (id, c) = self.flatten(o.child, depth + 1, errors);
                    if o.weight == 0.0 {
                        err(errors, BuildErrorKind::Unreachable { child: id });
                    }
                    can.succeed |= c.succeed;
                    flat.push(FlatOption {
                        weight: o.weight,
                        considerations: o.considerations,
                        running_bonus: o.running_bonus,
                        child: id,
                    });
                }
                (Flat::Utility { options: flat }, can)
            }
            Node::Random { children } => {
                if children.is_empty() {
                    err(errors, BuildErrorKind::EmptyComposite);
                }
                let mut ids = Vec::new();
                let mut weights = Vec::new();
                let mut can = Can {
                    succeed: false,
                    fail: false,
                };
                for (weight, child) in children {
                    if !(weight.is_finite() && weight >= 0.0) {
                        err(errors, BuildErrorKind::BadWeight { value: weight });
                    }
                    let (id, c) = self.flatten(child, depth + 1, errors);
                    if weight == 0.0 {
                        err(errors, BuildErrorKind::Unreachable { child: id });
                    } else {
                        can.succeed |= c.succeed;
                        can.fail |= c.fail;
                    }
                    ids.push(id);
                    weights.push(weight);
                }
                (
                    Flat::Random {
                        children: ids,
                        weights,
                    },
                    can,
                )
            }
            Node::Invert(child) => {
                let (id, c) = self.flatten(*child, depth + 1, errors);
                (
                    Flat::Invert(id),
                    Can {
                        succeed: c.fail,
                        fail: c.succeed,
                    },
                )
            }
            Node::Succeed(child) => {
                let (id, c) = self.flatten(*child, depth + 1, errors);
                (
                    Flat::Succeed(id),
                    Can {
                        succeed: c.succeed || c.fail,
                        fail: false,
                    },
                )
            }
            Node::Repeat { times, child } => {
                if times == 0 {
                    err(errors, BuildErrorKind::ZeroCount);
                }
                let (id, c) = self.flatten(*child, depth + 1, errors);
                (Flat::Repeat { times, child: id }, c)
            }
            Node::Cooldown { steps, child } => {
                if steps == 0 {
                    err(errors, BuildErrorKind::ZeroCount);
                }
                let (id, c) = self.flatten(*child, depth + 1, errors);
                (
                    Flat::Cooldown { steps, child: id },
                    Can {
                        succeed: c.succeed,
                        fail: true,
                    },
                )
            }
            Node::Timeout { steps, child } => {
                if steps == 0 {
                    err(errors, BuildErrorKind::ZeroCount);
                }
                let (id, c) = self.flatten(*child, depth + 1, errors);
                (
                    Flat::Timeout { steps, child: id },
                    Can {
                        succeed: c.succeed,
                        fail: true,
                    },
                )
            }
        };
        self.nodes[at as usize] = flat;
        (at, can)
    }

    /// The number of nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// A fresh brain for this tree.
    pub fn brain(&self) -> BrainState {
        BrainState {
            ticks: 0,
            intent: None,
            fresh: false,
            outcome: None,
            memory: vec![0; self.nodes.len()],
            running: vec![false; self.nodes.len()],
        }
    }

    /// The action the brain is running, which the game writes to the entity as its intent.
    pub fn intent(&self, brain: &BrainState) -> Option<&A> {
        match self.nodes.get(brain.intent? as usize)? {
            Flat::Action(a) => Some(a),
            _ => None,
        }
    }

    /// Ticks the tree from the root for one step and returns the root's status. The game then
    /// reads [`Tree::intent`], carries it out, and calls [`BrainState::report`] when it
    /// finishes; the tree reads that report on the next tick.
    pub fn tick(&self, brain: &mut BrainState, ctx: &impl Context<C, K>, dice: Dice) -> Status
    where
        A: fmt::Debug,
        C: fmt::Debug,
        K: fmt::Debug,
    {
        self.run_tick(brain, ctx, dice, None)
    }

    /// [`Tree::tick`], also appending a text trace of the step to `trace`: one line per node
    /// visited, with its status, and each utility option's score. Tracing never changes the
    /// brain.
    pub fn tick_traced(
        &self,
        brain: &mut BrainState,
        ctx: &impl Context<C, K>,
        dice: Dice,
        trace: &mut String,
    ) -> Status
    where
        A: fmt::Debug,
        C: fmt::Debug,
        K: fmt::Debug,
    {
        self.run_tick(brain, ctx, dice, Some(trace))
    }

    fn run_tick(
        &self,
        brain: &mut BrainState,
        ctx: &impl Context<C, K>,
        dice: Dice,
        trace: Option<&mut String>,
    ) -> Status
    where
        A: fmt::Debug,
        C: fmt::Debug,
        K: fmt::Debug,
    {
        assert_eq!(
            brain.memory.len(),
            self.nodes.len(),
            "the brain was made for another tree"
        );
        let mut t = Ticker {
            tree: self,
            ctx,
            dice,
            now: brain.ticks,
            prev_intent: brain.intent,
            outcome: brain.outcome,
            consumed: false,
            new_intent: None,
            fresh: false,
            ticked: vec![false; self.nodes.len()],
            lines: trace.is_some().then(Vec::new),
            brain,
        };
        let status = t.run(0);
        let (new_intent, fresh, ticked, lines) = (t.new_intent, t.fresh, t.ticked, t.lines);
        if let (Some(trace), Some(lines)) = (trace, lines) {
            let _ = writeln!(trace, "tick {}", brain.ticks);
            for line in lines {
                let _ = writeln!(trace, "{line}");
            }
        }
        // A node that was running but wasn't reached this step was aborted.
        for (i, was) in ticked.iter().enumerate() {
            if !was && brain.running[i] {
                self.reset(brain, i as u32);
            }
        }
        brain.intent = new_intent;
        brain.fresh = fresh;
        brain.outcome = None;
        brain.ticks += 1;
        status
    }

    /// Clears a node's running memory. A cooldown's ready time is kept.
    fn reset(&self, brain: &mut BrainState, i: u32) {
        let i = i as usize;
        if !matches!(self.nodes[i], Flat::Cooldown { .. }) {
            brain.memory[i] = 0;
        }
        brain.running[i] = false;
    }

    /// Each option's score at node `node` for this brain and context, or `None` if it isn't a
    /// utility node. The running option's bonus is included.
    pub fn utility_scores(
        &self,
        node: u32,
        brain: &BrainState,
        ctx: &impl Context<C, K>,
    ) -> Option<Vec<f64>> {
        match self.nodes.get(node as usize)? {
            Flat::Utility { options } => Some(scores(options, brain.memory[node as usize], ctx)),
            _ => None,
        }
    }

    /// One line per node in depth-first order, indented by depth: its index, kind and settings.
    pub fn plan(&self) -> String
    where
        A: fmt::Debug,
        C: fmt::Debug,
        K: fmt::Debug,
    {
        let mut out = String::new();
        for i in 0..self.nodes.len() {
            let _ = writeln!(
                out,
                "{}{}",
                "  ".repeat(self.depth[i] as usize),
                self.describe(i)
            );
        }
        out
    }

    fn describe(&self, i: usize) -> String
    where
        A: fmt::Debug,
        C: fmt::Debug,
        K: fmt::Debug,
    {
        let memory = |m: bool| if m { " with memory" } else { "" };
        let what = match &self.nodes[i] {
            Flat::Action(a) => format!("action {a:?}"),
            Flat::Condition(c) => format!("condition {c:?}"),
            Flat::Sequence { memory: m, .. } => format!("sequence{}", memory(*m)),
            Flat::Selector { memory: m, .. } => format!("selector{}", memory(*m)),
            Flat::Utility { options } => {
                let parts: Vec<String> = options
                    .iter()
                    .map(|o| {
                        let inputs: Vec<String> = o
                            .considerations
                            .iter()
                            .map(|c| format!("{:?}", c.input))
                            .collect();
                        let bonus = if o.running_bonus > 0.0 {
                            format!(" bonus {}", o.running_bonus)
                        } else {
                            String::new()
                        };
                        format!("#{} x{} [{}]{bonus}", o.child, o.weight, inputs.join(", "))
                    })
                    .collect();
                format!("utility {}", parts.join("; "))
            }
            Flat::Random { children, weights } => {
                let parts: Vec<String> = children
                    .iter()
                    .zip(weights)
                    .map(|(c, w)| format!("#{c} x{w}"))
                    .collect();
                format!("random {}", parts.join(", "))
            }
            Flat::Invert(_) => "invert".into(),
            Flat::Succeed(_) => "succeed".into(),
            Flat::Repeat { times, .. } => format!("repeat {times}"),
            Flat::Cooldown { steps, .. } => format!("cooldown {steps} steps"),
            Flat::Timeout { steps, .. } => format!("timeout {steps} steps"),
        };
        format!("#{i} {what}")
    }
}

impl<A: fmt::Debug, C: fmt::Debug, K: fmt::Debug> Tree<A, C, K> {
    /// A node's index and kind for traces: utility and random nodes without their options.
    fn label(&self, i: usize) -> String {
        match &self.nodes[i] {
            Flat::Utility { .. } => format!("#{i} utility"),
            Flat::Random { .. } => format!("#{i} random"),
            _ => self.describe(i),
        }
    }
}

fn good_points(points: &[(f64, f64)]) -> bool {
    !points.is_empty()
        && points.iter().all(|&(x, y)| x.is_finite() && y.is_finite())
        && points.windows(2).all(|w| w[0].0 < w[1].0)
}

/// Scores, with `running` the running option's index plus 1 (0 for none).
fn scores<K, C>(options: &[FlatOption<K>], running: u32, ctx: &impl Context<C, K>) -> Vec<f64> {
    options
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let mut score = o.weight;
            for c in &o.considerations {
                score *= c.curve.apply(unit(ctx.input(&c.input)));
            }
            if running == i as u32 + 1 {
                score *= 1.0 + o.running_bonus;
            }
            score
        })
        .collect()
}

/// One entity's memory of its tree: what is running, the intent and the game's report on it.
/// It is part of the game's state, so it implements [`StateHash`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrainState {
    ticks: u32,
    intent: Option<u32>,
    fresh: bool,
    outcome: Option<Status>,
    /// Per node: a running child or option (plus 1), a repeat count, a start step, or a
    /// cooldown's ready step.
    memory: Vec<u32>,
    /// Per node: whether it reported running on its last tick.
    running: Vec<bool>,
}

impl BrainState {
    /// The game's report on the current intent: success or failure when it is done (running
    /// is the same as no report). The tree reads it on the next tick.
    pub fn report(&mut self, status: Status) {
        self.outcome = Some(status);
    }

    /// The index of the running action node, if any.
    pub fn intent_node(&self) -> Option<u32> {
        self.intent
    }

    /// Whether the intent started on the last tick (rather than continuing).
    pub fn intent_is_new(&self) -> bool {
        self.fresh
    }

    /// How many times the brain has been ticked; decorators count steps with it.
    pub fn ticks(&self) -> u32 {
        self.ticks
    }
}

impl StateHash for BrainState {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.ticks.hash_state(hasher);
        self.intent.is_some().hash_state(hasher);
        self.intent.unwrap_or(0).hash_state(hasher);
        self.fresh.hash_state(hasher);
        self.outcome.map_or(0, Status::code).hash_state(hasher);
        self.memory.hash_state(hasher);
        self.running.hash_state(hasher);
    }
}

struct Ticker<'a, A, C, K, X> {
    tree: &'a Tree<A, C, K>,
    brain: &'a mut BrainState,
    ctx: &'a X,
    dice: Dice,
    now: u32,
    prev_intent: Option<u32>,
    outcome: Option<Status>,
    /// Whether the previous intent's report has been read this tick.
    consumed: bool,
    new_intent: Option<u32>,
    fresh: bool,
    ticked: Vec<bool>,
    /// Trace lines, when tracing.
    lines: Option<Vec<String>>,
}

impl<A, C, K, X> Ticker<'_, A, C, K, X>
where
    A: fmt::Debug,
    C: fmt::Debug,
    K: fmt::Debug,
    X: Context<C, K>,
{
    fn run(&mut self, i: u32) -> Status {
        let at = i as usize;
        let tree = self.tree;
        let line = self.lines.as_mut().map(|lines| {
            let indent = "  ".repeat(tree.depth[at] as usize);
            lines.push(format!("{indent}{}", tree.label(at)));
            lines.len() - 1
        });
        let status = self.evaluate(i);
        self.ticked[at] = true;
        if status == Status::Running {
            self.brain.running[at] = true;
        } else {
            tree.reset(self.brain, i);
        }
        if let (Some(lines), Some(line)) = (self.lines.as_mut(), line) {
            lines[line] += " -> ";
            lines[line] += status.name();
        }
        status
    }

    /// A trace line under node `i`, before its children's lines.
    fn note(&mut self, i: u32, text: impl FnOnce() -> String) {
        let tree = self.tree;
        if let Some(lines) = self.lines.as_mut() {
            let indent = "  ".repeat(tree.depth[i as usize] as usize + 1);
            lines.push(format!("{indent}{}", text()));
        }
    }

    fn evaluate(&mut self, i: u32) -> Status {
        let tree = self.tree;
        let at = i as usize;
        match &tree.nodes[at] {
            Flat::Action(_) => {
                let continuing = self.prev_intent == Some(i) && !self.consumed;
                let status = if continuing {
                    self.consumed = true;
                    self.outcome.unwrap_or(Status::Running)
                } else {
                    Status::Running
                };
                if status == Status::Running {
                    self.new_intent = Some(i);
                    self.fresh = !continuing;
                }
                status
            }
            Flat::Condition(c) => {
                if self.ctx.condition(c) {
                    Status::Success
                } else {
                    Status::Failure
                }
            }
            Flat::Sequence { memory, children } => {
                let start = if *memory { self.brain.memory[at] } else { 0 };
                for (k, &child) in children.iter().enumerate().skip(start as usize) {
                    match self.run(child) {
                        Status::Success => {}
                        Status::Failure => return Status::Failure,
                        Status::Running => {
                            self.brain.memory[at] = k as u32;
                            return Status::Running;
                        }
                    }
                }
                Status::Success
            }
            Flat::Selector { memory, children } => {
                let start = if *memory { self.brain.memory[at] } else { 0 };
                for (k, &child) in children.iter().enumerate().skip(start as usize) {
                    match self.run(child) {
                        Status::Failure => {}
                        Status::Success => return Status::Success,
                        Status::Running => {
                            self.brain.memory[at] = k as u32;
                            return Status::Running;
                        }
                    }
                }
                Status::Failure
            }
            Flat::Utility { options } => {
                let scores = scores(options, self.brain.memory[at], self.ctx);
                self.note(i, || format!("scores {scores:?}"));
                let mut best: Option<usize> = None;
                for (k, &s) in scores.iter().enumerate() {
                    if s > 0.0 && best.is_none_or(|b| s > scores[b]) {
                        best = Some(k);
                    }
                }
                let Some(best) = best else {
                    return Status::Failure;
                };
                let status = self.run(options[best].child);
                if status == Status::Running {
                    self.brain.memory[at] = best as u32 + 1;
                }
                status
            }
            Flat::Random { children, weights } => {
                let chosen = match self.brain.memory[at] {
                    0 => {
                        let total: f64 = weights.iter().sum();
                        let draw = hash3(self.dice.entity, self.dice.step, i, self.dice.seed);
                        let u = to_unit_f64(draw) * total;
                        let mut sum = 0.0;
                        let mut pick = None;
                        for (k, &w) in weights.iter().enumerate() {
                            sum += w;
                            if w > 0.0 {
                                pick = Some(k);
                                if u < sum {
                                    break;
                                }
                            }
                        }
                        pick.unwrap_or(0)
                    }
                    m => m as usize - 1,
                };
                self.note(i, || format!("chose #{}", children[chosen]));
                let status = self.run(children[chosen]);
                if status == Status::Running {
                    self.brain.memory[at] = chosen as u32 + 1;
                }
                status
            }
            Flat::Invert(child) => match self.run(*child) {
                Status::Success => Status::Failure,
                Status::Failure => Status::Success,
                Status::Running => Status::Running,
            },
            Flat::Succeed(child) => match self.run(*child) {
                Status::Running => Status::Running,
                _ => Status::Success,
            },
            Flat::Repeat { times, child } => loop {
                match self.run(*child) {
                    Status::Running => return Status::Running,
                    Status::Failure => return Status::Failure,
                    Status::Success => {
                        self.brain.memory[at] += 1;
                        if self.brain.memory[at] >= *times {
                            return Status::Success;
                        }
                    }
                }
            },
            Flat::Cooldown { steps, child } => {
                let ready = self.brain.memory[at];
                if self.now < ready {
                    self.note(i, || format!("cooling until tick {ready}"));
                    return Status::Failure;
                }
                let status = self.run(*child);
                if status != Status::Running {
                    self.brain.memory[at] = self.now.saturating_add(1).saturating_add(*steps);
                }
                status
            }
            Flat::Timeout { steps, child } => {
                if !self.brain.running[at] {
                    self.brain.memory[at] = self.now;
                }
                if self.now.saturating_sub(self.brain.memory[at]) >= *steps {
                    self.note(i, || "timed out".into());
                    return Status::Failure;
                }
                self.run(*child)
            }
        }
    }
}
