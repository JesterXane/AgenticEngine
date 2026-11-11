//! Reads a bible from a parsed document. Every key is read or rejected: an unknown key is an
//! error that names its line.

use crate::Error;
use crate::bible::{
    Approval, Bible, Check, Class, Date, Domain, Exemplar, FORMAT_VERSION, Field, ForbiddenWork,
    Kind, Metric, Note, Override, Place, Record, Rule, Srgb8, Status, Style, Term, TextKind,
    TextRule, Value,
};
use crate::doc::{Entry, Item, Table};
use std::collections::BTreeMap;

/// A table's keys as they are read, so the unread ones can be rejected.
pub(crate) struct Fields<'t> {
    table: &'t Table,
    /// Where the table is, for messages: `the top level`, `[palette]`, `[[palette.color]]`.
    at: String,
    pub(crate) line: usize,
    read: Vec<String>,
}

impl<'t> Fields<'t> {
    pub(crate) fn new(table: &'t Table, at: String, line: usize) -> Fields<'t> {
        Fields {
            table,
            at,
            line,
            read: Vec::new(),
        }
    }

    pub(crate) fn take(&mut self, key: &str) -> Option<&'t Entry> {
        let entry = self.table.get(key)?;
        self.read.push(key.to_string());
        Some(entry)
    }

    pub(crate) fn require(&mut self, key: &str) -> Result<&'t Entry, Error> {
        self.take(key)
            .ok_or_else(|| Error::at(self.line, format!("{} needs `{key}`", self.at)))
    }

    /// Fails on the first unread key, by line.
    pub(crate) fn finish(self) -> Result<(), Error> {
        let unread = self
            .table
            .iter()
            .filter(|(k, _)| !self.read.iter().any(|r| r == k))
            .min_by_key(|(_, e)| e.line);
        match unread {
            Some((key, entry)) => Err(Error::at(
                entry.line,
                format!("unknown key `{key}` in {}", self.at),
            )),
            None => Ok(()),
        }
    }
}

pub(crate) fn string<'t>(e: &'t Entry, key: &str) -> Result<&'t str, Error> {
    match &e.item {
        Item::Str(s) => Ok(s),
        _ => Err(Error::at(e.line, format!("`{key}` must be a string"))),
    }
}

/// A string that isn't blank.
pub(crate) fn text(e: &Entry, key: &str) -> Result<String, Error> {
    let s = string(e, key)?;
    if s.trim().is_empty() {
        return Err(Error::at(e.line, format!("`{key}` must not be blank")));
    }
    Ok(s.to_string())
}

pub(crate) fn integer(e: &Entry, key: &str) -> Result<i64, Error> {
    match e.item {
        Item::Int(i) => Ok(i),
        _ => Err(Error::at(e.line, format!("`{key}` must be an integer"))),
    }
}

pub(crate) fn number(e: &Entry, key: &str) -> Result<f64, Error> {
    match e.item {
        Item::Int(i) => Ok(i as f64),
        Item::Float(f) => Ok(f),
        _ => Err(Error::at(e.line, format!("`{key}` must be a number"))),
    }
}

fn array<'t>(e: &'t Entry, key: &str) -> Result<&'t [Entry], Error> {
    match &e.item {
        Item::Array(a) => Ok(&a.items),
        _ => Err(Error::at(e.line, format!("`{key}` must be an array"))),
    }
}

pub(crate) fn table<'t>(e: &'t Entry, key: &str) -> Result<&'t Table, Error> {
    match &e.item {
        Item::Table(t) => Ok(t),
        _ => Err(Error::at(e.line, format!("`{key}` must be a table"))),
    }
}

/// A list of tables, `[[...]]`, each with its line.
pub(crate) fn tables<'t>(e: &'t Entry, at: &str) -> Result<Vec<(&'t Table, usize)>, Error> {
    let not_list = || {
        Error::at(
            e.line,
            format!("`{at}` must be a list of tables, written [[{at}]]"),
        )
    };
    let Item::Array(a) = &e.item else {
        return Err(not_list());
    };
    a.items
        .iter()
        .map(|item| match &item.item {
            Item::Table(t) => Ok((t, item.line)),
            _ => Err(not_list()),
        })
        .collect()
}

pub(crate) fn strings<'t>(e: &'t Entry, key: &str) -> Result<Vec<(&'t str, usize)>, Error> {
    array(e, key)?
        .iter()
        .map(|item| match &item.item {
            Item::Str(s) => Ok((s.as_str(), item.line)),
            _ => Err(Error::at(
                item.line,
                format!("`{key}` must be an array of strings"),
            )),
        })
        .collect()
}

fn terms(e: &Entry, key: &str) -> Result<Vec<Term>, Error> {
    strings(e, key)?
        .into_iter()
        .map(|(s, line)| Term::new(s).map_err(|m| Error::at(line, m)))
        .collect()
}

/// A table's entries in line order.
fn by_line(table: &Table) -> Vec<(&str, &Entry)> {
    let mut entries: Vec<(&str, &Entry)> = table.iter().collect();
    entries.sort_by_key(|(_, e)| e.line);
    entries
}

pub(crate) fn check_id(id: &str, line: usize, what: &str) -> Result<(), Error> {
    let word = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let ok = id.bytes().next().is_some_and(word)
        && id.bytes().all(|b| word(b) || b == b'-' || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(Error::at(
            line,
            format!(
                "{what} `{id}` must be lowercase letters, digits, `-` and `_`, starting with a letter or digit"
            ),
        ))
    }
}

fn id_field(f: &mut Fields<'_>) -> Result<(String, usize), Error> {
    let e = f.require("id")?;
    let id = string(e, "id")?;
    check_id(id, e.line, "the id")?;
    Ok((id.to_string(), e.line))
}

/// Ids are unique per domain (and among forbidden works), and never a rule name of the domain.
#[derive(Default)]
struct Ids(BTreeMap<(&'static str, String), usize>);

impl Ids {
    fn claim(&mut self, space: &'static str, id: &str, line: usize) -> Result<(), Error> {
        if let Some(domain) = Domain::from_name(space)
            && Field::from_key(domain, id).is_some()
        {
            return Err(Error::at(
                line,
                format!("the id `{id}` is a rule name in [{space}]; choose another"),
            ));
        }
        if let Some(first) = self.0.get(&(space, id.to_string())) {
            return Err(Error::at(
                line,
                format!("the id `{id}` is already used in {space} (line {first})"),
            ));
        }
        self.0.insert((space, id.to_string()), line);
        Ok(())
    }
}

/// The fields every rule shares. `text_only` rules (text rules and forbidden works) default to
/// the text check and take no other.
fn record(f: &mut Fields<'_>, id: String, text_only: bool) -> Result<Record, Error> {
    let line = f.line;
    let status = match f.take("status") {
        None => {
            return Err(Error::at(
                line,
                format!("{} needs a `status` ({})", f.at, Status::names()),
            ));
        }
        Some(e) => {
            let s = string(e, "status")?;
            Status::from_name(s).ok_or_else(|| {
                Error::at(
                    e.line,
                    format!("unknown status `{s}` (one of {})", Status::names()),
                )
            })?
        }
    };
    let check = match f.take("check") {
        Some(e) => {
            let s = string(e, "check")?;
            let check = Check::from_name(s).ok_or_else(|| {
                Error::at(
                    e.line,
                    format!("unknown check level `{s}` (one of {})", Check::names()),
                )
            })?;
            if text_only && check != Check::Text {
                return Err(Error::at(
                    e.line,
                    format!("{} is checked as `text`, not `{s}`", f.at),
                ));
            }
            check
        }
        None if text_only => Check::Text,
        None => {
            return Err(Error::at(
                line,
                format!("{} needs a `check` level ({})", f.at, Check::names()),
            ));
        }
    };
    let decided = match f.take("decided") {
        None => None,
        Some(e) => Some(Date::parse(string(e, "decided")?).map_err(|m| Error::at(e.line, m))?),
    };
    let decision = f
        .take("decision")
        .map(|e| text(e, "decision"))
        .transpose()?;
    let approval = match (decided, decision) {
        (Some(decided), Some(decision)) => Some(Approval { decided, decision }),
        (None, None) => None,
        (Some(_), None) => {
            return Err(Error::at(
                line,
                format!(
                    "{} has `decided` but no `decision`: cite the DECISIONS.md row's date and title together",
                    f.at
                ),
            ));
        }
        (None, Some(_)) => {
            return Err(Error::at(
                line,
                format!("{} has a `decision` but no `decided` date", f.at),
            ));
        }
    };
    if approval.is_some() && status != Status::Approved {
        return Err(Error::at(
            line,
            format!("{} cites a decision, but only approved rules do", f.at),
        ));
    }
    let rationale = optional(f, "rationale")?;
    let source = optional(f, "source")?;
    Ok(Record {
        id,
        status,
        check,
        approval,
        rationale,
        source,
        line,
    })
}

/// An optional string, empty when absent.
fn optional(f: &mut Fields<'_>, key: &str) -> Result<String, Error> {
    Ok(match f.take(key) {
        None => String::new(),
        Some(e) => string(e, key)?.to_string(),
    })
}

fn pair(e: &Entry) -> Result<[&Entry; 2], Error> {
    let items = array(e, "value")?;
    match items {
        [a, b] => Ok([a, b]),
        _ => Err(Error::at(e.line, "`value` must be a pair, [low, high]")),
    }
}

fn value(e: &Entry, kind: Kind) -> Result<Value, Error> {
    let err = |m: String| Error::at(e.line, format!("`value` {m}"));
    let unit = |v: f64| {
        if (0.0..=1.0).contains(&v) {
            Ok(v)
        } else {
            Err(err(format!("must be from 0 to 1, not {v}")))
        }
    };
    let non_negative = |v: f64| {
        if v >= 0.0 {
            Ok(v)
        } else {
            Err(err(format!("must be at least 0, not {v}")))
        }
    };
    let range = |check: &dyn Fn(f64) -> Result<f64, Error>| -> Result<Value, Error> {
        let [a, b] = pair(e)?;
        let low = check(number(a, "value")?)?;
        let high = check(number(b, "value")?)?;
        if low > high {
            return Err(err(format!("must be [low, high], not [{low}, {high}]")));
        }
        Ok(Value::Range(low, high))
    };
    match kind {
        Kind::Fraction => Ok(Value::Number(unit(number(e, "value")?)?)),
        Kind::NonNegative | Kind::Distance => Ok(Value::Number(non_negative(number(e, "value")?)?)),
        Kind::UnitRange => range(&unit),
        Kind::AnyNumber => Ok(Value::Number(number(e, "value")?)),
        Kind::AnyRange => range(&|v| Ok(v)),
        Kind::NonNegativeRange => range(&non_negative),
        Kind::Flag => match e.item {
            Item::Bool(b) => Ok(Value::Flag(b)),
            _ => Err(err("must be true or false".into())),
        },
        Kind::Count | Kind::PositiveCount => {
            let n = integer(e, "value")?;
            let least = if kind == Kind::Count { 0 } else { 1 };
            if n < least {
                return Err(err(format!("must be at least {least}, not {n}")));
            }
            Ok(Value::Count(n))
        }
        Kind::Size => {
            let [a, b] = pair(e)?;
            let side = |x: &Entry| -> Result<u32, Error> {
                let n = integer(x, "value")?;
                u32::try_from(n)
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| err(format!("sides must be at least 1, not {n}")))
            };
            Ok(Value::Size(side(a)?, side(b)?))
        }
        Kind::Color => {
            let s = string(e, "value")?;
            Ok(Value::Color(
                Srgb8::from_hex(s).map_err(|m| Error::at(e.line, m))?,
            ))
        }
        Kind::Colors => {
            let colors = strings(e, "value")?
                .into_iter()
                .map(|(s, line)| Srgb8::from_hex(s).map_err(|m| Error::at(line, m)))
                .collect::<Result<Vec<_>, _>>()?;
            if colors.is_empty() {
                return Err(err("must list at least one colour".into()));
            }
            Ok(Value::Colors(colors))
        }
    }
}

fn tolerance(e: &Entry, kind: Kind) -> Result<f64, Error> {
    let t = number(e, "tolerance")?;
    if t < 0.0 {
        return Err(Error::at(
            e.line,
            format!("`tolerance` must be at least 0, not {t}"),
        ));
    }
    // On a yes/no rule the tolerance is how much of the image may break it (`DECISIONS.md`,
    // 2026-11-11, "Track G, M15 open points": pure black and pure white allow a share).
    if kind == Kind::Flag && t > 1.0 {
        return Err(Error::at(
            e.line,
            format!(
                "`tolerance` on a yes/no rule is a share of the image, so it must be at most 1, not {t}"
            ),
        ));
    }
    if matches!(kind, Kind::Fraction | Kind::UnitRange) && t > 1.0 {
        return Err(Error::at(
            e.line,
            format!("`tolerance` on a value from 0 to 1 must be at most 1, not {t}"),
        ));
    }
    Ok(t)
}

/// The record plus value, tolerance and metric.
fn rule_fields(f: &mut Fields<'_>, id: String, kind: Kind) -> Result<Rule, Error> {
    let record = record(f, id, false)?;
    let value = f.take("value").map(|e| value(e, kind)).transpose()?;
    if value.is_none() && record.status != Status::Pending {
        return Err(Error::at(
            f.line,
            format!(
                "{} needs a `value` (only a pending rule may leave it out)",
                f.at
            ),
        ));
    }
    let tolerance = f
        .take("tolerance")
        .map(|e| tolerance(e, kind))
        .transpose()?;
    let metric = match f.take("metric") {
        Some(e) if kind.takes_metric() => {
            let s = string(e, "metric")?;
            Some(Metric::from_name(s).ok_or_else(|| {
                Error::at(
                    e.line,
                    format!("unknown metric `{s}` (one of {})", Metric::names()),
                )
            })?)
        }
        Some(e) => {
            return Err(Error::at(
                e.line,
                format!("{} isn't a colour rule, so it takes no `metric`", f.at),
            ));
        }
        None if kind.takes_metric() => Some(Metric::DeltaEOk),
        None => None,
    };
    Ok(Rule {
        record,
        value,
        tolerance,
        metric,
    })
}

/// A rule written as its own table or an inline table: `key = { value = ..., status = ... }`.
fn value_rule(e: &Entry, at: String, id: &str, kind: Kind) -> Result<Rule, Error> {
    let t = match &e.item {
        Item::Table(t) => t,
        _ => {
            return Err(Error::at(
                e.line,
                format!(
                    "`{id}` must be a rule table, such as {{ value = ..., status = \"proposed\", check = \"pixel\" }}"
                ),
            ));
        }
    };
    let mut f = Fields::new(t, at, e.line);
    let rule = rule_fields(&mut f, id.to_string(), kind)?;
    f.finish()?;
    Ok(rule)
}

/// The typed fields of `domain` in a table at `prefix` (`palette`, `places.cistern.palette`).
fn field_rules(
    f: &mut Fields<'_>,
    domain: Domain,
    prefix: &str,
    rules: &mut BTreeMap<Field, Rule>,
) -> Result<(), Error> {
    for field in Field::of(domain) {
        if let Some(e) = f.take(field.key()) {
            let at = format!("[{prefix}.{}]", field.key());
            rules.insert(field, value_rule(e, at, field.key(), field.kind())?);
        }
    }
    Ok(())
}

/// A place's or class's layer: its `palette`, `line_shape` and `characters` sub-tables.
fn layer(f: &mut Fields<'_>, prefix: &str) -> Result<BTreeMap<Field, Rule>, Error> {
    let mut rules = BTreeMap::new();
    for domain in [
        Domain::Palette,
        Domain::LineShape,
        Domain::Characters,
        Domain::Sound,
    ] {
        if let Some(e) = f.take(domain.name()) {
            let at = format!("{prefix}.{}", domain.name());
            let mut inner = Fields::new(table(e, domain.name())?, format!("[{at}]"), e.line);
            field_rules(&mut inner, domain, &at, &mut rules)?;
            inner.finish()?;
        }
    }
    Ok(rules)
}

fn color(t: &Table, line: usize, ids: &mut Ids) -> Result<Rule, Error> {
    let mut f = Fields::new(t, "[[palette.color]]".into(), line);
    let (id, id_line) = id_field(&mut f)?;
    ids.claim("palette", &id, id_line)?;
    let rule = rule_fields(&mut f, id, Kind::Color)?;
    f.finish()?;
    Ok(rule)
}

fn note(t: &Table, line: usize, domain: Domain, ids: &mut Ids) -> Result<Note, Error> {
    let mut f = Fields::new(t, format!("[[{}.note]]", domain.name()), line);
    let (id, id_line) = id_field(&mut f)?;
    ids.claim(domain.name(), &id, id_line)?;
    let text = text(f.require("text")?, "text")?;
    let record = record(&mut f, id, false)?;
    f.finish()?;
    Ok(Note {
        domain,
        record,
        text,
    })
}

fn text_rule(t: &Table, line: usize, domain: Domain, ids: &mut Ids) -> Result<TextRule, Error> {
    let at = format!("[[{}.rule]]", domain.name());
    let mut f = Fields::new(t, at.clone(), line);
    let (id, id_line) = id_field(&mut f)?;
    ids.claim(domain.name(), &id, id_line)?;
    let applies = f.require("applies_to")?;
    let mut applies_to = Vec::new();
    for (name, name_line) in strings(applies, "applies_to")? {
        let kind = TextKind::from_name(name).ok_or_else(|| {
            Error::at(
                name_line,
                format!("unknown text kind `{name}` (one of {})", TextKind::names()),
            )
        })?;
        if applies_to.contains(&kind) {
            return Err(Error::at(
                name_line,
                format!("`applies_to` names `{name}` twice"),
            ));
        }
        applies_to.push(kind);
    }
    if applies_to.is_empty() {
        return Err(Error::at(
            applies.line,
            format!(
                "`applies_to` must name at least one of {}",
                TextKind::names()
            ),
        ));
    }
    let forbid = f.take("forbid").map(|e| terms(e, "forbid")).transpose()?;
    let cite_when = f
        .take("cite_when")
        .map(|e| terms(e, "cite_when"))
        .transpose()?;
    let (forbid, cite_when) = (forbid.unwrap_or_default(), cite_when.unwrap_or_default());
    let mut classes: Vec<String> = Vec::new();
    if let Some(e) = f.take("classes") {
        if domain != Domain::Subjects {
            return Err(Error::at(
                e.line,
                "only a subjects rule lists `classes`".to_string(),
            ));
        }
        for (name, name_line) in strings(e, "classes")? {
            if classes.iter().any(|class| class == name) {
                return Err(Error::at(
                    name_line,
                    format!("`classes` names `{name}` twice"),
                ));
            }
            classes.push(name.to_owned());
        }
    }
    if forbid.is_empty() && cite_when.is_empty() && classes.is_empty() {
        return Err(Error::at(
            line,
            format!("{at} needs `forbid` or `cite_when` terms, or `classes`"),
        ));
    }
    let record = record(&mut f, id, true)?;
    f.finish()?;
    Ok(TextRule {
        domain,
        record,
        applies_to,
        forbid,
        cite_when,
        classes,
    })
}

fn domain_table(bible: &mut Bible, ids: &mut Ids, domain: Domain, e: &Entry) -> Result<(), Error> {
    let t = table(e, domain.name())?;
    if domain == Domain::Ui {
        if let Some((key, entry)) = by_line(t).first() {
            return Err(Error::at(
                entry.line,
                format!(
                    "the `ui` domain is reserved: nothing in it is decided yet, so `{key}` can't be set"
                ),
            ));
        }
        return Ok(());
    }
    let mut f = Fields::new(t, format!("[{}]", domain.name()), e.line);
    field_rules(&mut f, domain, domain.name(), &mut bible.rules)?;
    if domain == Domain::Palette
        && let Some(list) = f.take("color")
    {
        for (t, line) in tables(list, "palette.color")? {
            bible.colors.push(color(t, line, ids)?);
        }
    }
    if domain.has_notes()
        && let Some(list) = f.take("note")
    {
        for (t, line) in tables(list, &format!("{}.note", domain.name()))? {
            bible.notes.push(note(t, line, domain, ids)?);
        }
    }
    if domain.has_text_rules()
        && let Some(list) = f.take("rule")
    {
        for (t, line) in tables(list, &format!("{}.rule", domain.name()))? {
            bible.text_rules.push(text_rule(t, line, domain, ids)?);
        }
    }
    f.finish()
}

fn places(bible: &mut Bible, e: &Entry) -> Result<(), Error> {
    for (id, entry) in by_line(table(e, "places")?) {
        check_id(id, entry.line, "the place")?;
        let at = format!("places.{id}");
        let mut f = Fields::new(table(entry, id)?, format!("[{at}]"), entry.line);
        let script = f
            .take("script")
            .map(|s| value_rule(s, format!("[{at}.script]"), "script", Kind::Colors))
            .transpose()?;
        let backdrop = match f.take("backdrop") {
            Some(e) => {
                let name = text(e, "backdrop")?;
                check_id(&name, e.line, "the backdrop")?;
                Some(name)
            }
            None => None,
        };
        let rules = layer(&mut f, &at)?;
        f.finish()?;
        bible.places.insert(
            id.to_string(),
            Place {
                id: id.to_string(),
                backdrop,
                script,
                rules,
                line: entry.line,
            },
        );
    }
    Ok(())
}

fn classes(bible: &mut Bible, e: &Entry) -> Result<(), Error> {
    for (id, entry) in by_line(table(e, "classes")?) {
        check_id(id, entry.line, "the class")?;
        let at = format!("classes.{id}");
        let mut f = Fields::new(table(entry, id)?, format!("[{at}]"), entry.line);
        let Some(style_entry) = f.take("style") else {
            return Err(Error::at(
                entry.line,
                format!("class `{id}` needs a `style` ({})", Style::names()),
            ));
        };
        let name = string(style_entry, "style")?;
        let style = Style::from_name(name).ok_or_else(|| {
            Error::at(
                style_entry.line,
                format!("unknown style `{name}` (one of {})", Style::names()),
            )
        })?;
        if !bible.styles.contains(&style) {
            return Err(Error::at(
                style_entry.line,
                format!("class `{id}` uses style `{name}`, which `styles` doesn't declare"),
            ));
        }
        let rules = layer(&mut f, &at)?;
        f.finish()?;
        bible.classes.insert(
            id.to_string(),
            Class {
                id: id.to_string(),
                style,
                rules,
                line: entry.line,
            },
        );
    }
    Ok(())
}

fn override_field(path: &str, line: usize) -> Result<Field, Error> {
    let bad = || {
        Error::at(
            line,
            format!(
                "`{path}` isn't a rule an override can change; name a layered rule such as `palette.max_chroma`"
            ),
        )
    };
    let (domain, key) = path.split_once('.').ok_or_else(bad)?;
    let domain = Domain::from_name(domain).ok_or_else(bad)?;
    Field::from_key(domain, key).ok_or_else(bad)
}

fn overrides(bible: &mut Bible, e: &Entry) -> Result<(), Error> {
    let mut seen: BTreeMap<(String, Field), usize> = BTreeMap::new();
    for (t, line) in tables(e, "override")? {
        let mut f = Fields::new(t, "[[override]]".into(), line);
        let asset = text(f.require("asset")?, "asset")?;
        let rule_entry = f.require("rule")?;
        let field = override_field(string(rule_entry, "rule")?, rule_entry.line)?;
        let Some(reason_entry) = f.take("reason") else {
            return Err(Error::at(line, "an override needs a `reason`, for the log"));
        };
        let reason = text(reason_entry, "reason")?;
        let rule = rule_fields(&mut f, field.key().to_string(), field.kind())?;
        f.finish()?;
        if let Some(first) = seen.get(&(asset.clone(), field)) {
            return Err(Error::at(
                line,
                format!(
                    "`{asset}` already overrides `{}` (line {first})",
                    field.path()
                ),
            ));
        }
        seen.insert((asset.clone(), field), line);
        bible.overrides.push(Override {
            asset,
            field,
            reason,
            rule,
        });
    }
    Ok(())
}

/// Whether text is a SHA-256 as the bible and recipes write one: 64 lowercase hex digits.
pub(crate) fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether a path is relative, with `/` separators and no empty, `.` or `..` parts.
pub(crate) fn is_relative_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// A path relative to the exemplar store, with `/` separators and no `.` or `..` parts.
fn exemplar_path(path: &str, line: usize) -> Result<(), Error> {
    if is_relative_path(path) {
        Ok(())
    } else {
        Err(Error::at(
            line,
            format!(
                "the exemplar path `{path}` must be relative, with `/` separators and no `.` or `..` parts"
            ),
        ))
    }
}

fn exemplars(bible: &mut Bible, e: &Entry) -> Result<(), Error> {
    for (t, line) in tables(e, "exemplar")? {
        let mut f = Fields::new(t, "[[exemplar]]".into(), line);
        let path_entry = f.require("path")?;
        let path = string(path_entry, "path")?;
        exemplar_path(path, path_entry.line)?;
        if let Some(first) = bible.exemplars.iter().find(|x| x.path == path) {
            return Err(Error::at(
                path_entry.line,
                format!(
                    "the exemplar `{path}` is already listed (line {})",
                    first.line
                ),
            ));
        }
        let sha_entry = f.require("sha256")?;
        let sha256 = string(sha_entry, "sha256")?;
        if !is_sha256(sha256) {
            return Err(Error::at(
                sha_entry.line,
                format!("`sha256` must be 64 lowercase hex digits, not `{sha256}`"),
            ));
        }
        let role = text(f.require("role")?, "role")?;
        let date_entry = f.require("owner_date")?;
        let owner_date = Date::parse(string(date_entry, "owner_date")?)
            .map_err(|m| Error::at(date_entry.line, m))?;
        f.finish()?;
        bible.exemplars.push(Exemplar {
            path: path.to_string(),
            sha256: sha256.to_string(),
            role,
            owner_date,
            line,
        });
    }
    Ok(())
}

fn forbidden_works(bible: &mut Bible, ids: &mut Ids, e: &Entry) -> Result<(), Error> {
    for (t, line) in tables(e, "forbidden_work")? {
        let mut f = Fields::new(t, "[[forbidden_work]]".into(), line);
        let (id, id_line) = id_field(&mut f)?;
        ids.claim("forbidden_work", &id, id_line)?;
        let names_entry = f.require("names")?;
        let names = terms(names_entry, "names")?;
        if names.is_empty() {
            return Err(Error::at(
                names_entry.line,
                "`names` must list at least one name",
            ));
        }
        let record = record(&mut f, id, true)?;
        f.finish()?;
        bible.forbidden_works.push(ForbiddenWork { record, names });
    }
    Ok(())
}

fn styles(e: &Entry) -> Result<Vec<Style>, Error> {
    let mut styles = Vec::new();
    for (name, line) in strings(e, "styles")? {
        let style = Style::from_name(name).ok_or_else(|| {
            Error::at(
                line,
                format!("unknown style `{name}` (one of {})", Style::names()),
            )
        })?;
        if styles.contains(&style) {
            return Err(Error::at(line, format!("`styles` names `{name}` twice")));
        }
        styles.push(style);
    }
    if styles.is_empty() {
        return Err(Error::at(
            e.line,
            format!(
                "`styles` must name the looks the bible uses ({})",
                Style::names()
            ),
        ));
    }
    Ok(styles)
}

pub(crate) fn bible(doc: &Table) -> Result<Bible, Error> {
    let mut f = Fields::new(doc, "the top level".into(), 1);
    // The version first, so a newer file gives this error rather than one about a key.
    let Some(format) = f.take("format") else {
        return Err(Error::at(
            1,
            format!("a bible starts with `format = {FORMAT_VERSION}`"),
        ));
    };
    let n = integer(format, "format")?;
    if n != i64::from(FORMAT_VERSION) {
        return Err(Error::at(
            format.line,
            format!("format {n} isn't one this engine reads; it reads format {FORMAT_VERSION}"),
        ));
    }
    let name = text(f.require("name")?, "name")?;
    let styles = styles(f.require("styles")?)?;
    let mut bible = Bible {
        name,
        styles,
        rules: BTreeMap::new(),
        colors: Vec::new(),
        notes: Vec::new(),
        text_rules: Vec::new(),
        forbidden_works: Vec::new(),
        places: BTreeMap::new(),
        classes: BTreeMap::new(),
        overrides: Vec::new(),
        exemplars: Vec::new(),
        hash: crate::doc::content_hash(doc),
    };
    let mut ids = Ids::default();
    for &domain in Domain::ALL {
        if domain == Domain::Places {
            continue;
        }
        if let Some(e) = f.take(domain.name()) {
            domain_table(&mut bible, &mut ids, domain, e)?;
        }
    }
    if let Some(e) = f.take("places") {
        places(&mut bible, e)?;
    }
    if let Some(e) = f.take("classes") {
        classes(&mut bible, e)?;
    }
    if let Some(e) = f.take("override") {
        overrides(&mut bible, e)?;
    }
    if let Some(e) = f.take("exemplar") {
        exemplars(&mut bible, e)?;
    }
    if let Some(e) = f.take("forbidden_work") {
        forbidden_works(&mut bible, &mut ids, e)?;
    }
    f.finish()?;
    Ok(bible)
}
