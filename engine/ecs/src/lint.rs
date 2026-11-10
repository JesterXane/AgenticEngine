//! The reflection lint (`DECISIONS.md`, "ECS reflection lint, step 11"): what saves, snapshots and
//! agents can't see. `world.reflection_lint()` reports it as text for the console and JSON for agents;
//! nothing fails on its own. Components opaque by choice, `#[component(opaque)]`, are listed apart.

use crate::dsl::short_name;
use crate::json::write_str;
use crate::world::World;

/// A row component over this many bytes cuts a 16 KB chunk's rows (`docs/design/ecs.md`, "Large
/// components": over 1 KB).
pub const LARGE_COMPONENT: u64 = 1024;

/// What a finding is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingKind {
    /// A component with no reflection, and no `#[component(opaque)]` saying that's meant.
    OpaqueComponent,
    /// A field `#[reflect(skip)]` leaves out.
    SkippedField,
    /// A resource present but not registered with `register_reflected_resource`.
    UnreflectedResource,
    /// A registered relation with no `REFLECT`.
    UnreflectedRelation,
    /// A pending signal's payload not registered with `register_reflected_signal`.
    UnreflectedSignal,
    /// A row component over [`LARGE_COMPONENT`] bytes.
    LargeComponent,
}

impl FindingKind {
    /// Its name in the report's JSON.
    pub fn key(self) -> &'static str {
        match self {
            FindingKind::OpaqueComponent => "opaque_component",
            FindingKind::SkippedField => "skipped_field",
            FindingKind::UnreflectedResource => "unreflected_resource",
            FindingKind::UnreflectedRelation => "unreflected_relation",
            FindingKind::UnreflectedSignal => "unreflected_signal",
            FindingKind::LargeComponent => "large_component",
        }
    }

    /// Its name in the report's text.
    fn label(self) -> &'static str {
        match self {
            FindingKind::OpaqueComponent => "opaque component",
            FindingKind::SkippedField => "skipped field",
            FindingKind::UnreflectedResource => "unreflected resource",
            FindingKind::UnreflectedRelation => "unreflected relation",
            FindingKind::UnreflectedSignal => "unreflected signal",
            FindingKind::LargeComponent => "large component",
        }
    }

    /// Why it matters, and what to do.
    pub fn why(self) -> &'static str {
        match self {
            FindingKind::OpaqueComponent => {
                "saves, snapshots, diffs and agent views leave it out; derive `Reflect`, or mark it \
                 `#[component(opaque)]` if that's meant"
            }
            FindingKind::SkippedField => {
                "saves and snapshots drop it, and a load fills it with `Default`"
            }
            FindingKind::UnreflectedResource => {
                "saves and snapshots leave it out; register it with `register_reflected_resource`"
            }
            FindingKind::UnreflectedRelation => {
                "saves and snapshots leave its pairs out; give it a `REFLECT`"
            }
            FindingKind::UnreflectedSignal => {
                "a save refuses it while it's pending, and snapshots drop it; register it with \
                 `register_reflected_signal`"
            }
            FindingKind::LargeComponent => {
                "over 1 KB, it cuts how many rows a 16 KB chunk holds; split its hot and cold parts, \
                 or store the cold part sparse"
            }
        }
    }
}

/// One thing saves, snapshots or agents can't see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub kind: FindingKind,
    /// The type's short name.
    pub name: String,
    /// For a skipped field, the field: `cache`, or `Variant.field` in an enum.
    pub field: Option<String>,
    /// For a large component, its size.
    pub bytes: Option<u64>,
}

impl Finding {
    fn new(kind: FindingKind, name: String) -> Finding {
        Finding {
            kind,
            name,
            field: None,
            bytes: None,
        }
    }
}

/// The lint's report: findings by kind, each kind in registration order, and the components opaque
/// on purpose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflectionLint {
    pub findings: Vec<Finding>,
    pub opaque_on_purpose: Vec<String>,
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    write_str(&mut out, text);
    out
}

impl ReflectionLint {
    /// A readable list, one finding a line.
    pub fn to_text(&self) -> String {
        let mut out = match self.findings.len() {
            0 => "reflection lint: no findings\n".to_owned(),
            1 => "reflection lint: 1 finding\n".to_owned(),
            n => format!("reflection lint: {n} findings\n"),
        };
        for f in &self.findings {
            let what = match (&f.field, f.bytes) {
                (Some(field), _) => format!("`{}.{field}`", f.name),
                (None, Some(bytes)) => format!("`{}` ({bytes} bytes)", f.name),
                (None, None) => format!("`{}`", f.name),
            };
            out.push_str(&format!("- {} {what}: {}\n", f.kind.label(), f.kind.why()));
        }
        if !self.opaque_on_purpose.is_empty() {
            out.push_str(&format!(
                "opaque on purpose: {}\n",
                self.opaque_on_purpose.join(", ")
            ));
        }
        out
    }

    /// The report as JSON: `{"findings": [{"kind", "name", "field"?, "bytes"?, "why"}],
    /// "opaque_on_purpose": [names]}`.
    pub fn to_json(&self) -> String {
        let findings: Vec<String> = self
            .findings
            .iter()
            .map(|f| {
                let mut out = format!(
                    "{{\"kind\":{},\"name\":{}",
                    quoted(f.kind.key()),
                    quoted(&f.name)
                );
                if let Some(field) = &f.field {
                    out.push_str(&format!(",\"field\":{}", quoted(field)));
                }
                if let Some(bytes) = f.bytes {
                    out.push_str(&format!(",\"bytes\":{bytes}"));
                }
                out.push_str(&format!(",\"why\":{}}}", quoted(f.kind.why())));
                out
            })
            .collect();
        let on_purpose: Vec<String> = self.opaque_on_purpose.iter().map(|n| quoted(n)).collect();
        format!(
            "{{\"findings\":[{}],\"opaque_on_purpose\":[{}]}}",
            findings.join(","),
            on_purpose.join(",")
        )
    }
}

impl World {
    /// What saves, snapshots and agents can't see: opaque components, skipped fields, unreflected
    /// resources, relations and pending signal payloads, and large components. The engine's own types
    /// and relation marks are left out.
    pub fn reflection_lint(&self) -> ReflectionLint {
        let infos: Vec<&crate::component::ComponentInfo> = self
            .components
            .ids()
            .map(|id| self.components.info(id))
            .filter(|info| info.kind != Some("Pair") && !info.name.starts_with("engine_ecs::"))
            .collect();
        let mut findings = Vec::new();
        let mut opaque_on_purpose = Vec::new();
        for info in &infos {
            if info.reflect.is_some() {
                continue;
            }
            if info.opaque_on_purpose {
                opaque_on_purpose.push(info.short_name());
            } else {
                findings.push(Finding::new(
                    FindingKind::OpaqueComponent,
                    info.short_name(),
                ));
            }
        }
        for info in &infos {
            let Some(reflect) = info.reflect else {
                continue;
            };
            for field in (reflect.skipped)() {
                findings.push(Finding {
                    field: Some(field.to_owned()),
                    ..Finding::new(FindingKind::SkippedField, info.short_name())
                });
            }
        }
        for (type_id, name) in self.resources.names() {
            if name.starts_with("engine_ecs::")
                || self
                    .reflected_resources
                    .iter()
                    .any(|r| r.type_id == *type_id)
            {
                continue;
            }
            findings.push(Finding::new(
                FindingKind::UnreflectedResource,
                short_name(name),
            ));
        }
        for name in self.components.relations.unreflected_names() {
            findings.push(Finding::new(
                FindingKind::UnreflectedRelation,
                short_name(name),
            ));
        }
        let mut signals: Vec<String> = Vec::new();
        for pending in self.timers.pending() {
            let reflected = self
                .reflected_signals
                .iter()
                .any(|s| s.type_id == pending.payload_type);
            let name = short_name(pending.payload_name);
            if !reflected && !signals.contains(&name) {
                signals.push(name);
            }
        }
        findings.extend(
            signals
                .into_iter()
                .map(|name| Finding::new(FindingKind::UnreflectedSignal, name)),
        );
        for info in &infos {
            let size = info.spec.size();
            if info.kind.is_none() && !info.sparse && size > LARGE_COMPONENT {
                findings.push(Finding {
                    bytes: Some(size),
                    ..Finding::new(FindingKind::LargeComponent, info.short_name())
                });
            }
        }
        ReflectionLint {
            findings,
            opaque_on_purpose,
        }
    }
}
