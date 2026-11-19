//! The geography document: a game's regions, the links between them, and how place feelings fade.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds place feelings, step 6"):
//! - **Regions:** up to 256, each with a name and tags. A region's id is its place in the document.
//! - **Links:** written once each, naming two regions and a travel cost that holds both ways,
//!   unless the link is marked one-way.
//! - **One fade rate** for every region's place feelings, given as a half-life or as the
//!   formula's rate.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;

use crate::data::{DataError, Report, join, member, number, read_rate};

/// The most regions a geography can have: a mind holds one feeling for each.
pub const MAX_REGIONS: usize = 256;

/// A region's id: its place in the geography document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(pub u8);

/// One region of a game's world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    /// The region's name, such as `mill`.
    pub name: String,
    /// The game's own tags for it, such as `work` or `river`.
    pub tags: Vec<String>,
    /// How much room it has, in walkable tiles, if the world.s data says (routines build 8c,
    /// "This will be a data point in world construction"): what a gathering.s `room` is
    /// measured against.
    pub space: Option<u32>,
}

/// A way out of a region: where it leads and what the trip costs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Link {
    /// The region the link leads to.
    pub to: RegionId,
    /// The travel cost, above 0, in whatever unit the game uses.
    pub cost: f32,
}

/// The geography document.
///
/// ```json
/// {
///   "regions": [ { "name": "mill", "tags": ["work"] }, { "name": "market" }, { "name": "ford" } ],
///   "links": [
///     { "between": ["mill", "market"], "cost": 3 },
///     { "between": ["mill", "ford"], "cost": 2, "one_way": true }
///   ],
///   "place_feelings": { "half_life_seconds": 259200 }
/// }
/// ```
///
/// A one-way link holds from the first region to the second.
#[derive(Clone, Debug, PartialEq)]
pub struct Geography {
    regions: Vec<Region>,
    links: Vec<Vec<Link>>,
    feeling_rate_per_second: f64,
}

impl Geography {
    /// Reads the `geography` document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<Geography, Vec<DataError>> {
        let mut report = Report::new("geography");
        let mut geography = Geography {
            regions: Vec::new(),
            links: Vec::new(),
            feeling_rate_per_second: 0.0,
        };
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["regions", "links", "place_feelings"]);
            let names = read_regions(&mut report, &members, &mut geography.regions);
            geography.links = read_links(&mut report, &members, &names);
            if let Some(value) = report.required("", &members, "place_feelings")
                && let Some(entry) = report.object("place_feelings", value)
            {
                report.keys(
                    "place_feelings",
                    entry,
                    &["half_life_seconds", "rate_per_second"],
                );
                if let Some(rate) = read_rate(&mut report, "place_feelings", entry) {
                    geography.feeling_rate_per_second = rate;
                }
            }
        }
        report.finish(geography)
    }

    /// The regions, in the document's order.
    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// A region's id, by name.
    pub fn region(&self, name: &str) -> Option<RegionId> {
        self.regions
            .iter()
            .position(|region| region.name == name)
            .map(|index| RegionId(index as u8))
    }

    /// A region, by id.
    pub fn get(&self, id: RegionId) -> Option<&Region> {
        self.regions.get(usize::from(id.0))
    }

    /// Whether a region has a tag. A region that doesn't exist has none.
    pub fn has_tag(&self, id: RegionId, tag: &str) -> bool {
        self.get(id)
            .is_some_and(|region| region.tags.iter().any(|known| known == tag))
    }

    /// The ways out of a region, in the order the links were written. A region that doesn't
    /// exist has none.
    pub fn links(&self, from: RegionId) -> &[Link] {
        self.links
            .get(usize::from(from.0))
            .map_or(&[], Vec::as_slice)
    }

    /// The rate every region's place feelings fade at: the spec's λ, per second of game time.
    pub fn feeling_rate_per_second(&self) -> f64 {
        self.feeling_rate_per_second
    }
}

/// Reads the regions into `regions`. Returns every written region's name by its place in the
/// document, with nothing for one whose name was bad, so links can still be checked against the
/// good ones.
fn read_regions(
    report: &mut Report,
    members: &[(String, Json)],
    regions: &mut Vec<Region>,
) -> Vec<Option<String>> {
    let mut names = Vec::new();
    let Some(items) = report.array("", members, "regions") else {
        return names;
    };
    if items.is_empty() {
        report.error("regions", "needs at least one region");
    }
    if items.len() > MAX_REGIONS {
        report.error(
            "regions",
            format!(
                "has {} regions, and a mind holds feelings for at most {MAX_REGIONS}",
                items.len()
            ),
        );
    }
    let mut taken = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let path = format!("regions[{index}]");
        let Some(entry) = report.object(&path, item) else {
            names.push(None);
            continue;
        };
        report.keys(&path, entry, &["name", "tags", "space"]);
        let name = report
            .required(&path, entry, "name")
            .and_then(|value| report.name(join(&path, "name"), value, &mut taken));
        let tags = read_tags(report, &path, entry);
        let space = match member(entry, "space") {
            None => Some(None),
            Some(value) => {
                let space = crate::data::number(value)
                    .filter(|space| {
                        space.fract() == 0.0 && *space >= 0.0 && *space <= f64::from(u32::MAX)
                    })
                    .map(|space| space as u32);
                if space.is_none() {
                    report.error(
                        join(&path, "space"),
                        format!(
                            "has to be a whole number, 0 or more, and is {}",
                            value.to_text()
                        ),
                    );
                }
                space.map(Some)
            }
        };
        names.push(name.clone());
        if let (Some(name), Some(tags), Some(space)) = (name, tags, space) {
            regions.push(Region { name, tags, space });
        }
    }
    names
}

/// A region's tags: an array of strings, none empty and none twice. Leaving `tags` out means none.
fn read_tags(report: &mut Report, path: &str, entry: &[(String, Json)]) -> Option<Vec<String>> {
    let Some(value) = member(entry, "tags") else {
        return Some(Vec::new());
    };
    let tags_path = join(path, "tags");
    let Some(items) = value.as_array() else {
        report.error(
            tags_path,
            format!("has to be an array, and is {}", value.kind()),
        );
        return None;
    };
    let mut tags: Vec<String> = Vec::new();
    let mut good = true;
    for (index, item) in items.iter().enumerate() {
        let tag_path = format!("{tags_path}[{index}]");
        match item.as_str() {
            None => {
                report.error(
                    tag_path,
                    format!("has to be a string, and is {}", item.kind()),
                );
                good = false;
            }
            Some("") => {
                report.error(tag_path, "is empty");
                good = false;
            }
            Some(tag) if tags.iter().any(|known| known == tag) => {
                report.error(tag_path, format!("\"{tag}\" is listed twice"));
                good = false;
            }
            Some(tag) => tags.push(tag.to_string()),
        }
    }
    good.then_some(tags)
}

/// Reads the links into one list of ways out per written region.
fn read_links(
    report: &mut Report,
    members: &[(String, Json)],
    names: &[Option<String>],
) -> Vec<Vec<Link>> {
    let mut links: Vec<Vec<Link>> = vec![Vec::new(); names.len().min(MAX_REGIONS)];
    // Each way already linked, with the link that did it: (from, to, link index).
    let mut made: Vec<(usize, usize, usize)> = Vec::new();
    let Some(items) = report.array("", members, "links") else {
        return links;
    };
    for (index, item) in items.iter().enumerate() {
        let path = format!("links[{index}]");
        let Some(entry) = report.object(&path, item) else {
            continue;
        };
        report.keys(&path, entry, &["between", "cost", "one_way"]);
        let ends = read_ends(report, &path, entry, names);
        let cost = report.required(&path, entry, "cost").and_then(|value| {
            let cost = number(value).filter(|&cost| cost > 0.0);
            if cost.is_none() {
                report.error(
                    join(&path, "cost"),
                    format!("has to be a number above 0, and is {}", value.to_text()),
                );
            }
            cost
        });
        let one_way = match member(entry, "one_way") {
            None => Some(false),
            Some(value) => {
                let flag = value.as_bool();
                if flag.is_none() {
                    report.error(
                        join(&path, "one_way"),
                        format!("has to be true or false, and is {}", value.to_text()),
                    );
                }
                flag
            }
        };
        let (Some((from, to)), Some(cost), Some(one_way)) = (ends, cost, one_way) else {
            continue;
        };
        let mut ways = vec![(from, to)];
        if !one_way {
            ways.push((to, from));
        }
        let clash = ways.iter().find_map(|&(a, b)| {
            made.iter()
                .find(|&&(from, to, _)| (from, to) == (a, b))
                .map(|&(_, _, earlier)| (a, b, earlier))
        });
        if let Some((a, b, earlier)) = clash {
            let name = |place: usize| names[place].as_deref().unwrap_or("");
            report.error(
                path,
                format!(
                    "links {} to {}, which links[{earlier}] already does",
                    name(a),
                    name(b)
                ),
            );
            continue;
        }
        for (a, b) in ways {
            made.push((a, b, index));
            if a < links.len() && b < MAX_REGIONS {
                links[a].push(Link {
                    to: RegionId(b as u8),
                    cost: cost as f32,
                });
            }
        }
    }
    links
}

/// A link's two ends, as places in the document: two different region names.
fn read_ends(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    names: &[Option<String>],
) -> Option<(usize, usize)> {
    let value = report.required(path, entry, "between")?;
    let between_path = join(path, "between");
    let pair = match value.as_array() {
        Some([Json::Str(first), Json::Str(second)]) => Some((first, second)),
        _ => None,
    };
    let Some((first, second)) = pair else {
        report.error(
            between_path,
            format!("has to be two region names, and is {}", value.to_text()),
        );
        return None;
    };
    let mut place = |index: usize, name: &String| {
        let found = names
            .iter()
            .position(|known| known.as_deref() == Some(name.as_str()));
        if found.is_none() {
            report.error(
                format!("{between_path}[{index}]"),
                format!("\"{name}\" isn't a region"),
            );
        }
        found
    };
    let (from, to) = (place(0, first), place(1, second));
    let (from, to) = (from?, to?);
    if from == to {
        report.error(between_path, "links a region to itself");
        return None;
    }
    Some((from, to))
}
