//! Behavior trees as plain Rust values: engine node enums whose leaves name the game's own
//! action (`A`), condition (`C`) and utility input (`K`) types. No closures, so a data-file
//! loader can produce the same values later.

use engine_core::ease::Ease;

/// One node of a tree, as authored. [`crate::Tree::build`] checks and flattens it.
#[derive(Clone, Debug, PartialEq)]
pub enum Node<A, C, K> {
    /// A leaf the game carries out: it becomes the entity's intent while it runs.
    Action(A),
    /// A leaf the game answers at once, from read-only state.
    Condition(C),
    /// Runs children in order until one fails or runs. Without memory it starts from the first
    /// child every step, so earlier children (such as conditions) guard the running one.
    Sequence {
        memory: bool,
        children: Vec<Node<A, C, K>>,
    },
    /// Runs children in order until one succeeds or runs. Without memory it starts from the
    /// first child every step, so a higher-priority child that succeeds or runs aborts a
    /// lower-priority running one: the reactive selector.
    Selector {
        memory: bool,
        children: Vec<Node<A, C, K>>,
    },
    /// Scores every option and runs the best (Merrill, Game AI Pro ch. 10).
    Utility {
        options: Vec<UtilityOption<A, C, K>>,
    },
    /// Picks one child by weight when it starts, through `hash3`, and keeps it while it runs.
    Random { children: Vec<(f64, Node<A, C, K>)> },
    /// Swaps success and failure.
    Invert(Box<Node<A, C, K>>),
    /// Turns failure into success.
    Succeed(Box<Node<A, C, K>>),
    /// Runs the child until it has succeeded `times` times; fails as soon as it fails.
    Repeat {
        times: u32,
        child: Box<Node<A, C, K>>,
    },
    /// After the child finishes, fails for `steps` steps without running it.
    Cooldown {
        steps: u32,
        child: Box<Node<A, C, K>>,
    },
    /// Fails, aborting the child, once the child has run for `steps` steps.
    Timeout {
        steps: u32,
        child: Box<Node<A, C, K>>,
    },
}

/// One choice of a utility selector. Its score is `weight` times the product of its
/// considerations, times `1 + running_bonus` while it is the running option.
#[derive(Clone, Debug, PartialEq)]
pub struct UtilityOption<A, C, K> {
    pub weight: f64,
    pub considerations: Vec<Consideration<K>>,
    pub running_bonus: f64,
    pub child: Node<A, C, K>,
}

/// A game input, clamped to `[0, 1]`, shaped by a curve.
#[derive(Clone, Debug, PartialEq)]
pub struct Consideration<K> {
    pub input: K,
    pub curve: Curve,
}

/// How a consideration shapes its input. Outputs are clamped to `[0, 1]`.
#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// One of the engine's easing functions.
    Ease(Ease),
    /// Straight lines through `(x, y)` points in increasing x, flat beyond the ends.
    Piecewise(Vec<(f64, f64)>),
}

impl Curve {
    /// The curve at `x`, which is clamped to `[0, 1]` first (NaN reads as 0); the result is
    /// clamped to `[0, 1]` too.
    pub fn apply(&self, x: f64) -> f64 {
        let x = unit(x);
        let y = match self {
            Curve::Ease(ease) => ease.apply(x),
            Curve::Piecewise(points) => piecewise(points, x),
        };
        unit(y)
    }
}

/// Clamps to `[0, 1]`, with NaN as 0.
pub(crate) fn unit(x: f64) -> f64 {
    if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) }
}

fn piecewise(points: &[(f64, f64)], x: f64) -> f64 {
    let Some(&(x0, y0)) = points.first() else {
        return 0.0;
    };
    if x <= x0 {
        return y0;
    }
    for pair in points.windows(2) {
        let ((xa, ya), (xb, yb)) = (pair[0], pair[1]);
        if x <= xb {
            let t = (x - xa) / (xb - xa);
            return (1.0 - t) * ya + t * yb;
        }
    }
    points[points.len() - 1].1
}

/// A leaf the game carries out.
pub fn action<A, C, K>(a: A) -> Node<A, C, K> {
    Node::Action(a)
}

/// A leaf the game answers at once.
pub fn condition<A, C, K>(c: C) -> Node<A, C, K> {
    Node::Condition(c)
}

/// A sequence that starts from its first child every step.
pub fn sequence<A, C, K>(children: Vec<Node<A, C, K>>) -> Node<A, C, K> {
    Node::Sequence {
        memory: false,
        children,
    }
}

/// A sequence that resumes at its running child.
pub fn sequence_with_memory<A, C, K>(children: Vec<Node<A, C, K>>) -> Node<A, C, K> {
    Node::Sequence {
        memory: true,
        children,
    }
}

/// The reactive selector: it starts from its first child every step.
pub fn selector<A, C, K>(children: Vec<Node<A, C, K>>) -> Node<A, C, K> {
    Node::Selector {
        memory: false,
        children,
    }
}

/// A selector that resumes at its running child.
pub fn selector_with_memory<A, C, K>(children: Vec<Node<A, C, K>>) -> Node<A, C, K> {
    Node::Selector {
        memory: true,
        children,
    }
}

/// A utility selector over `options`.
pub fn utility<A, C, K>(options: Vec<UtilityOption<A, C, K>>) -> Node<A, C, K> {
    Node::Utility { options }
}

/// A utility option of weight 1 with no considerations and no running bonus yet.
pub fn option<A, C, K>(child: Node<A, C, K>) -> UtilityOption<A, C, K> {
    UtilityOption {
        weight: 1.0,
        considerations: Vec::new(),
        running_bonus: 0.0,
        child,
    }
}

impl<A, C, K> UtilityOption<A, C, K> {
    pub fn weight(mut self, weight: f64) -> Self {
        self.weight = weight;
        self
    }

    pub fn consider(mut self, input: K, curve: Curve) -> Self {
        self.considerations.push(Consideration { input, curve });
        self
    }

    pub fn running_bonus(mut self, bonus: f64) -> Self {
        self.running_bonus = bonus;
        self
    }
}

/// A weighted random selector.
pub fn random<A, C, K>(children: Vec<(f64, Node<A, C, K>)>) -> Node<A, C, K> {
    Node::Random { children }
}

pub fn invert<A, C, K>(child: Node<A, C, K>) -> Node<A, C, K> {
    Node::Invert(Box::new(child))
}

pub fn succeed<A, C, K>(child: Node<A, C, K>) -> Node<A, C, K> {
    Node::Succeed(Box::new(child))
}

pub fn repeat<A, C, K>(times: u32, child: Node<A, C, K>) -> Node<A, C, K> {
    Node::Repeat {
        times,
        child: Box::new(child),
    }
}

pub fn cooldown<A, C, K>(steps: u32, child: Node<A, C, K>) -> Node<A, C, K> {
    Node::Cooldown {
        steps,
        child: Box::new(child),
    }
}

pub fn timeout<A, C, K>(steps: u32, child: Node<A, C, K>) -> Node<A, C, K> {
    Node::Timeout {
        steps,
        child: Box::new(child),
    }
}
