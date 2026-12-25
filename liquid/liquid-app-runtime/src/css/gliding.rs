use super::cascade::Pass;
use super::computed::Computed;
use super::selector::Generated;
use super::tokens::Token;
use super::variables::Variables;
use crate::{MAX_CSS_GLIDE_STEPS, MAX_CSS_GLIDES, MAX_WORKER_RESPONSE_BYTES};
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

pub type Part = (usize, Option<Generated>);

const RATE: f64 = 60.0;
const SHARE: usize = 4;
const JUMP: f64 = 1e-4;

type Value = Rc<Vec<Token>>;

#[derive(Clone)]
struct Glide {
    from: Value,
    to: Value,
    start: f64,
    length: f64,
    curve: Json,
}

impl Glide {
    fn at(&self, now: f64) -> Value {
        let share = ((now - self.start) / self.length).clamp(0.0, 1.0);
        match share {
            _ if now < self.start => self.from.clone(),
            1.0 => self.to.clone(),
            _ => mixed(&self.from, &self.to, eased(&self.curve, share))
                .map_or_else(|| self.to.clone(), Rc::new),
        }
    }

    fn end(&self) -> f64 {
        self.start + self.length
    }

    fn jumps(&self) -> impl Iterator<Item = f64> {
        let count = match self.curve[0].as_str() {
            Some("steps") => self.curve[1].as_f64().unwrap_or(0.0) as usize,
            _ => 0,
        };
        let count = if count > MAX_CSS_GLIDE_STEPS {
            0
        } else {
            count
        };
        (0..=count)
            .filter(move |_| count > 0)
            .map(move |step| self.start + self.length * step as f64 / count as f64)
    }
}

struct Seen {
    variables: Rc<Variables>,
    glides: BTreeMap<Rc<str>, Glide>,
}

#[derive(Default)]
pub struct Moves {
    seen: HashMap<u64, Seen>,
}

#[derive(Default)]
pub struct Gliding {
    pub watched: Vec<(Part, Rc<Computed>)>,
    pub given: HashMap<Part, Vec<(Rc<str>, Value)>>,
    pub step: usize,
    pub shut: usize,
}

impl Gliding {
    pub fn mark(&self, part: Part) -> Option<String> {
        let given = self.given.contains_key(&part);
        given.then(|| format!("|glide {part:?} {}", self.step))
    }
}

impl Pass<'_, '_> {
    pub fn watch(&mut self, part: Part, computed: &Rc<Computed>) {
        let hidden = self.counting.hidden + self.gliding.shut;
        let shown = hidden == 0 && computed.word("display") != "none";
        if shown && self.gliding.step == 0 && !self.open.registered.is_empty() {
            self.gliding.watched.push((part, computed.clone()));
        }
    }
}

fn cycled(values: &Json, at: usize) -> &Json {
    match values.as_array().filter(|values| !values.is_empty()) {
        Some(values) => &values[at % values.len()],
        None => &Json::Null,
    }
}

fn moves(computed: &Computed) -> bool {
    let names = computed.values.get("transition-property");
    let names = names.and_then(Json::as_array);
    names.is_some_and(|names| !names.is_empty())
}

fn listed(computed: &Computed, name: &str) -> Option<usize> {
    let names = computed.values.get("transition-property")?.as_array()?;
    names.iter().rposition(|entry| {
        let listed = entry.as_array();
        listed.is_some_and(|listed| listed.iter().any(|held| held == name))
    })
}

fn timing(computed: &Computed, name: &str) -> Option<(f64, f64, Json)> {
    let held = |name: &str| computed.values.get(name).unwrap_or(&Json::Null);
    let at = listed(computed, name)?;
    let seconds = |name| cycled(held(name), at).as_f64().unwrap_or(0.0);
    let (length, delay) = (seconds("transition-duration"), seconds("transition-delay"));
    let curve = cycled(held("transition-timing-function"), at).clone();
    (length + delay > 0.0).then_some((length.max(1e-6), delay, curve))
}

impl Moves {
    fn follow(&mut self, pass: &Pass<'_, '_>, now: f64) -> Vec<(Part, BTreeMap<Rc<str>, Glide>)> {
        let mut before = std::mem::take(&mut self.seen);
        let mut moving = Vec::new();
        for (part, computed) in &pass.gliding.watched {
            let key = name_of(pass, *part);
            let old = before.remove(&key);
            let mut glides = BTreeMap::new();
            let old = old.filter(|_| moves(computed));
            for name in pass.open.registered.keys() {
                let Some(old) = &old else { break };
                let (Some(was), Some(to)) =
                    (old.variables.get(*name), computed.variables.get(*name))
                else {
                    continue;
                };
                let running = old.glides.get(*name).filter(|glide| glide.end() > now);
                if running.map_or(was, |glide| &glide.to) == to {
                    if let Some(glide) = running.filter(|_| listed(computed, name).is_some()) {
                        glides.insert((*name).into(), glide.clone());
                    }
                    continue;
                }
                let from = running.map_or_else(|| was.clone(), |glide| glide.at(now));
                let Some((length, delay, curve)) = timing(computed, name) else {
                    continue;
                };
                if mixed(&from, to, 0.5).is_some() {
                    let (start, to) = (now + delay, to.clone());
                    let glide = Glide {
                        from,
                        to,
                        start,
                        length,
                        curve,
                    };
                    glides.insert((*name).into(), glide);
                }
            }
            if moving.len() == MAX_CSS_GLIDES {
                glides.clear();
            }
            if !glides.is_empty() {
                moving.push((*part, glides.clone()));
            }
            let variables = computed.variables.clone();
            self.seen.insert(key, Seen { variables, glides });
        }
        moving
    }

    fn halt(&mut self) {
        for seen in self.seen.values_mut() {
            seen.glides.clear();
        }
    }
}

fn name_of(pass: &Pass<'_, '_>, (index, generated): Part) -> u64 {
    let mut hasher = DefaultHasher::new();
    generated.hash(&mut hasher);
    pass.elements.trail(index, &mut |tag, key, place| {
        (tag, key, place).hash(&mut hasher);
    });
    hasher.finish()
}

pub fn glide(
    pass: &mut Pass<'_, '_>,
    tree: &mut Json,
    base: &Computed,
    moves: &mut Moves,
    now: f64,
) {
    let moving = moves.follow(pass, now);
    let ends = moving
        .iter()
        .flat_map(|(_, glides)| glides.values().map(Glide::end));
    let span = ends.fold(now, f64::max) - now;
    if span <= 0.0 {
        return;
    }
    let steps = ((span * RATE).ceil().max(2.0) as usize)
        .min(MAX_CSS_GLIDE_STEPS)
        .min(pass.elements.work.turns());
    let (styles, bytes) = (pass.table.len(), pass.bytes);
    let mut shown = Vec::new();
    let times = times(&moving, now, span, steps);
    for (step, at) in times.iter().enumerate() {
        pass.gliding.step = step + 1;
        pass.gliding.given = moving
            .iter()
            .map(|(part, glides)| {
                let values = glides
                    .iter()
                    .map(|(name, glide)| (name.clone(), glide.at(now + at)));
                (*part, values.collect())
            })
            .collect();
        let made = pass.again(base);
        let heavy = pass.bytes - bytes > MAX_WORKER_RESPONSE_BYTES / SHARE;
        match made {
            Ok(made) if !heavy => shown.push(made),
            _ => {
                pass.table.truncate(styles);
                moves.halt();
                return;
            }
        }
    }
    let ended: Vec<_> = moving
        .iter()
        .map(|(part, glides)| {
            let names = glides
                .iter()
                .map(|(name, glide)| json!([name.to_string(), glide.length]));
            (part.0, names.collect::<Vec<_>>())
        })
        .collect();
    let times: Vec<f64> = times.into_iter().chain([span]).collect();
    mark(tree, &shown.iter().collect::<Vec<_>>(), &times, &ended);
}

fn times(
    moving: &[(Part, BTreeMap<Rc<str>, Glide>)],
    now: f64,
    span: f64,
    most: usize,
) -> Vec<f64> {
    let glides = moving.iter().flat_map(|(_, glides)| glides.values());
    let mut jumps: Vec<f64> = glides
        .flat_map(Glide::jumps)
        .map(|jump| jump - now)
        .filter(|jump| *jump > JUMP && *jump < span - JUMP)
        .collect();
    jumps.sort_by(f64::total_cmp);
    jumps.dedup_by(|one, other| (*one - *other).abs() < 2.0 * JUMP);
    let glides = || moving.iter().flat_map(|(_, glides)| glides.values());
    let mut edges: Vec<f64> = glides()
        .flat_map(|glide| [glide.start - now, glide.end() - now])
        .filter(|edge| *edge > JUMP && *edge < span - JUMP)
        .chain([0.0, span])
        .collect();
    edges.sort_by(f64::total_cmp);
    edges.dedup_by(|one, other| (*one - *other).abs() < 2.0 * JUMP);
    if edges.len() > most {
        edges = vec![0.0, span];
    }
    if 2 * jumps.len() + edges.len() > most {
        jumps.clear();
    }
    let moves = |lane: &&[f64]| {
        glides()
            .any(|glide| glide.start - now < lane[1] - JUMP && glide.end() - now > lane[0] + JUMP)
    };
    let lanes: Vec<&[f64]> = edges.windows(2).filter(moves).collect();
    let rest = most - 2 * jumps.len() - (edges.len() - 1);
    let mut shares = vec![1.0; lanes.len()];
    let gap = |(lane, share): (&&[f64], &f64)| (lane[1] - lane[0]) / share;
    for _ in 0..rest {
        let gaps = lanes.iter().zip(&shares).map(gap).enumerate();
        let widest = gaps.max_by(|(_, one), (_, other)| one.total_cmp(other));
        let Some((at, _)) = widest else { break };
        shares[at] += 1.0;
    }
    let inner = lanes.iter().zip(&shares).flat_map(|(lane, share)| {
        let step = (lane[1] - lane[0]) / share;
        (1..*share as usize).map(move |at| lane[0] + step * at as f64)
    });
    let mut times: Vec<f64> = inner
        .chain(edges[..edges.len() - 1].iter().copied())
        .filter(|time| jumps.iter().all(|jump| (jump - time).abs() > JUMP))
        .chain(
            jumps
                .iter()
                .flat_map(|jump| [jump - JUMP, jump + JUMP / 1e3]),
        )
        .collect();
    times.sort_by(f64::total_cmp);
    times
}

fn mark(tree: &mut Json, shown: &[&Json], times: &[f64], ended: &[(usize, Vec<Json>)]) {
    let ids: Vec<&Json> = shown.iter().map(|shown| &shown["s"]).collect();
    if ids.iter().any(|id| **id != tree["s"]) {
        let names = ended.iter().find(|(index, _)| tree["id"] == *index);
        tree["mv"] = json!([times, ids, names.map_or(&[][..], |(_, names)| names)]);
    }
    let Some(children) = tree["children"].as_array_mut() else {
        return;
    };
    let same = |shown: &&Json| shown["children"].as_array().map(Vec::len) == Some(children.len());
    if !shown.iter().all(same) {
        return;
    }
    for (at, child) in children.iter_mut().enumerate() {
        if child.is_object() {
            let kids: Vec<&Json> = shown.iter().map(|shown| &shown["children"][at]).collect();
            mark(child, &kids, times, ended);
        }
    }
}

fn mixed(from: &[Token], to: &[Token], share: f64) -> Option<Vec<Token>> {
    if from.len() != to.len() || from.is_empty() {
        return None;
    }
    let mix = |a: f64, b: f64| a + (b - a) * share;
    let pairs = from.iter().zip(to);
    let made = pairs.map(|pair| match pair {
        (Token::Number(a), Token::Number(b)) => Some(Token::Number(mix(*a, *b))),
        (Token::Percent(a), Token::Percent(b)) => Some(Token::Percent(mix(*a, *b))),
        (Token::Dimension(a, unit), Token::Dimension(b, other)) if unit == other => {
            Some(Token::Dimension(mix(*a, *b), unit.clone()))
        }
        (Token::Function(name, a), Token::Function(other, b))
            if name == other && name == "color" =>
        {
            painted(a, b, share).map(|parts| Token::Function(name.clone(), parts))
        }
        (a, b) if matches!(a, Token::Space | Token::Comma) && a == b => Some(a.clone()),
        (a, b) if is_length(a) && is_length(b) => {
            let part = |token: &Token, share: f64| {
                let inner = [
                    token.clone(),
                    Token::Space,
                    Token::Delim('*'),
                    Token::Space,
                    Token::Number(share),
                ];
                Token::Group('(', inner.to_vec())
            };
            let parts = [
                part(a, 1.0 - share),
                Token::Space,
                Token::Delim('+'),
                Token::Space,
                part(b, share),
            ];
            Some(Token::Function("calc".into(), parts.to_vec()))
        }
        _ => None,
    });
    made.collect()
}

fn is_length(token: &Token) -> bool {
    matches!(token, Token::Percent(_))
        || matches!(token, Token::Dimension(_, unit) if unit == "px")
        || matches!(token, Token::Function(name, _) if name == "calc")
}

fn painted(from: &[Token], to: &[Token], share: f64) -> Option<Vec<Token>> {
    let numbers = |parts: &[Token]| {
        let numbers = parts.iter().filter_map(|part| match part {
            Token::Number(number) => Some(*number),
            _ => None,
        });
        <[f64; 4]>::try_from(numbers.collect::<Vec<_>>()).ok()
    };
    let ([.., a], [.., b]) = (numbers(from)?, numbers(to)?);
    let (from, to) = (numbers(from)?, numbers(to)?);
    let alpha = a + (b - a) * share;
    let blend = |at: usize| match alpha > 0.0 {
        true => (from[at] * a * (1.0 - share) + to[at] * b * share) / alpha,
        false => 0.0,
    };
    let parts = [Token::Ident("srgb".into())]
        .into_iter()
        .chain([0, 1, 2].map(|at| Token::Number(blend(at))))
        .chain([Token::Delim('/'), Token::Number(alpha.clamp(0.0, 1.0))]);
    Some(parts.collect())
}

fn eased(curve: &Json, share: f64) -> f64 {
    let number = |at: usize| curve[at].as_f64().unwrap_or(0.0);
    match curve[0].as_str() {
        Some("cb") => bent([number(1), number(2), number(3), number(4)], share),
        Some("steps") => {
            let (count, edge) = (number(1), curve[2].as_str().unwrap_or("end"));
            let led = f64::from(matches!(edge, "start" | "both"));
            let jumps = match edge {
                "none" => count - 1.0,
                "both" => count + 1.0,
                _ => count,
            };
            (((share * count).floor() + led) / jumps).clamp(0.0, 1.0)
        }
        Some("linear") => {
            let points = curve[1].as_array().map_or(&[][..], Vec::as_slice);
            let place = |point: &Json, at: usize| point[at].as_f64().unwrap_or(0.0);
            let next = points
                .iter()
                .skip(1)
                .position(|point| share <= place(point, 1));
            let next = next.map_or(points.len().saturating_sub(1), |at| at + 1);
            let (Some(before), Some(after)) = (points.get(next.wrapping_sub(1)), points.get(next))
            else {
                return points.first().map_or(share, |point| place(point, 0));
            };
            let span = place(after, 1) - place(before, 1);
            match span > 0.0 {
                true => {
                    place(before, 0)
                        + (place(after, 0) - place(before, 0)) * (share - place(before, 1)) / span
                }
                false => place(after, 0),
            }
        }
        _ => share,
    }
}

fn bent([x1, y1, x2, y2]: [f64; 4], share: f64) -> f64 {
    let along = |a: f64, b: f64, s: f64| {
        3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3)
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..32 {
        let middle = f64::midpoint(low, high);
        match along(x1, x2, middle) < share {
            true => low = middle,
            false => high = middle,
        }
    }
    along(y1, y2, low)
}

#[cfg(test)]
mod tests {
    use super::{Moves, Token, mixed};
    use crate::MAX_CSS_GLIDE_STEPS;
    use crate::css::{Styles, Surroundings, style_after};
    use serde_json::{Value as Json, json};

    const CSS: &str = "
        @property --w { syntax: '<length>'; inherits: true; initial-value: 0px; }
        div { transition: --w 1s linear; }
        div.on { --w: 100px; }
        p { width: var(--w, 0px); }
    ";

    fn shown(css: &str, moves: &mut Moves, class: &str, now: f64) -> Json {
        let styles = Styles::new(&[("a.css", css)]).expect("styles");
        let words = json!({"type": "p", "props": {}, "children": ["x"]});
        let page = json!({"type": "div", "props": {"className": class}, "children": [words]});
        let around = Surroundings::default();
        style_after(&styles, &page, &around, Some((moves, now))).expect("tree")
    }

    fn widths(tree: &Json) -> Vec<f64> {
        let steps = &tree["children"][0]["children"][0]["mv"][1];
        let width = |id: &Json| {
            let style = &tree["css"]["styles"][id.as_u64().unwrap_or(0) as usize];
            style["width"].as_f64().unwrap_or(-1.0)
        };
        steps.as_array().into_iter().flatten().map(width).collect()
    }

    #[test]
    fn a_registered_property_moves_everything_that_reads_it() {
        let mut moves = Moves::default();
        assert!(widths(&shown(CSS, &mut moves, "", 0.0)).is_empty());
        let tree = shown(CSS, &mut moves, "on", 1.0);
        let steps = widths(&tree);
        assert_eq!(steps.len(), MAX_CSS_GLIDE_STEPS);
        assert_eq!((steps[0], steps[16]), (0.0, 50.0));
        assert_eq!(tree["children"][0]["mv"][2], json!([["--w", 1.0]]));
        let again = widths(&shown(CSS, &mut moves, "on", 1.5));
        assert_eq!((again[0], again[again.len() / 2]), (50.0, 75.0));
        let back = widths(&shown(CSS, &mut moves, "", 1.5));
        assert_eq!((back[0], back[back.len() / 2]), (50.0, 25.0));
        assert!(widths(&shown(CSS, &mut moves, "", 3.0)).is_empty());
    }

    #[test]
    fn the_state_a_change_ends_in_says_whether_it_glides() {
        let still = CSS.replacen("div { transition: --w 1s linear; }", "", 1);
        let css = format!("{still} div.on {{ transition: --w 1s linear; }}");
        let (mut moves, tree) = on(&css, 1.0);
        assert_eq!(widths(&tree)[16], 50.0);
        assert!(widths(&shown(&css, &mut moves, "", 1.5)).is_empty());
        assert_eq!(widths(&shown(&css, &mut moves, "on", 1.6))[16], 50.0);

        let css = format!("{CSS} div.on {{ transition: none; }}");
        let (mut moves, tree) = on(&css, 1.0);
        assert!(widths(&tree).is_empty());
        assert_eq!(widths(&shown(&css, &mut moves, "", 1.5))[16], 50.0);
    }

    #[test]
    fn what_was_hidden_does_not_glide_when_it_shows() {
        let css = format!("{CSS} div {{ display: none; }} div.on {{ display: block; }}");
        assert!(widths(&on(&css, 1.0).1).is_empty());
    }

    #[test]
    fn only_a_registered_property_named_in_the_transition_glides() {
        for (from, to) in [
            ("@property --w", "@property --v"),
            ("transition: --w", "transition: all"),
        ] {
            let css = CSS.replacen(from, to, 1);
            let mut moves = Moves::default();
            shown(&css, &mut moves, "", 0.0);
            assert!(
                widths(&shown(&css, &mut moves, "on", 1.0)).is_empty(),
                "{to}"
            );
        }
    }

    #[test]
    fn a_stepped_transition_jumps_at_its_steps() {
        let css = CSS.replacen("1s linear", "2s steps(4)", 1);
        let mut moves = Moves::default();
        shown(&css, &mut moves, "", 0.0);
        let tree = shown(&css, &mut moves, "on", 1.0);
        let times = &tree["children"][0]["children"][0]["mv"][0];
        let times: Vec<f64> = times
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Json::as_f64)
            .collect();
        let held = widths(&tree);
        assert_eq!(times.len(), held.len() + 1);
        let jumps = (1..held.len()).filter(|at| held[*at] != held[at - 1]);
        let jumps: Vec<_> = jumps
            .map(|at| (times[at], times[at] - times[at - 1] < 0.001))
            .collect();
        assert_eq!(jumps.len(), 3);
        for (jump, near) in jumps.iter().zip([0.5, 1.0, 1.5]) {
            assert!((jump.0 - near).abs() < 0.001 && jump.1, "{jumps:?}");
        }
    }

    fn on(css: &str, first: f64) -> (Moves, Json) {
        let mut moves = Moves::default();
        shown(css, &mut moves, "", 0.0);
        let tree = shown(css, &mut moves, "on", first);
        (moves, tree)
    }

    fn times(tree: &Json) -> Vec<f64> {
        let times = &tree["children"][0]["children"][0]["mv"][0];
        let times = times.as_array().into_iter().flatten();
        times.filter_map(Json::as_f64).collect()
    }

    #[test]
    fn a_property_no_longer_in_the_transition_stops() {
        let css = format!(
            "@property --v {{ syntax: '<length>'; inherits: true; initial-value: 0px; }} {CSS}
             div.on.off {{ transition-property: --v; }}"
        );
        let (mut moves, tree) = on(&css, 1.0);
        assert!(!widths(&tree).is_empty());
        assert!(widths(&shown(&css, &mut moves, "on off", 1.5)).is_empty());
        assert!(widths(&shown(&css, &mut moves, "on", 1.6)).is_empty());
    }

    #[test]
    fn a_transition_that_jumps_at_its_start_does_so_at_once() {
        let css = CSS.replacen("1s linear", "2s steps(4, start)", 1);
        let (_, tree) = on(&css, 1.0);
        assert_eq!(widths(&tree)[0], 25.0);
        let late = css.replacen("start)", "start) 1s", 1);
        let (_, tree) = on(&late, 1.0);
        let widths = widths(&tree);
        let first = widths.iter().position(|width| *width > 0.0).expect("moves");
        assert_eq!((widths[0], widths[first]), (0.0, 25.0));
        assert!((times(&tree)[first] - 1.0).abs() < 0.001);
    }

    #[test]
    fn a_short_transition_beside_a_long_one_starts_and_ends_on_time() {
        let css = format!(
            "@property --v {{ syntax: '<length>'; inherits: true; initial-value: 0px; }} {CSS}
             div {{ transition: --v 10s linear, --w 30ms linear 3.01s; }}
             div.on {{ --v: 9px; }} p {{ margin-left: var(--v); }}"
        );
        let (_, tree) = on(&css, 1.0);
        let (times, widths) = (times(&tree), widths(&tree));
        assert!(widths.len() <= MAX_CSS_GLIDE_STEPS);
        let near = |time: f64| {
            let at = times.iter().position(|at| (at - time).abs() < 1e-6);
            at.unwrap_or_else(|| panic!("{time} is not in {times:?}"))
        };
        assert_eq!(widths[near(3.01)], 0.0);
        assert_eq!(widths[near(3.04)], 100.0);
    }

    #[test]
    fn values_of_different_kinds_do_not_glide() {
        let one = |value: f64, unit: &str| [Token::Dimension(value, unit.into())];
        assert!(mixed(&one(1.0, "px"), &[Token::Percent(5.0)], 0.5).is_some());
        assert!(mixed(&one(1.0, "px"), &one(3.0, "s"), 0.5).is_none());
        assert!(mixed(&one(1.0, "deg"), &[Token::Percent(5.0)], 0.5).is_none());
    }

    #[test]
    fn a_moving_property_reaches_what_is_made_of_it_on_its_own_element() {
        let css = CSS
            .replacen("div {", "div { --half: calc(var(--w) / 2);", 1)
            .replacen("var(--w, 0px)", "var(--half)", 1);
        let widths = widths(&on(&css, 1.0).1);
        assert_eq!((widths[0], widths[16]), (0.0, 25.0));
    }

    #[test]
    fn a_transition_whose_frames_were_left_out_is_over() {
        let css = CSS.replacen("1s linear", "80ms linear", 1);
        let styles = Styles::new(&[("a.css", &css)]).expect("styles");
        let mut moves = Moves::default();
        let mut answer = |class: &str, from: usize, now| {
            let one = |at: usize| {
                let words = json!({"type": "p", "props": {}, "children": ["x"]});
                json!({"type": "div", "props": {"className": class, "key": at}, "children": [words]})
            };
            let all: Vec<_> = (from..80).map(one).collect();
            let page = json!({"type": "main", "props": {}, "children": all});
            let around = Surroundings::default();
            let tree = style_after(&styles, &page, &around, Some((&mut moves, now))).expect("tree");
            let moving = tree["children"][0]["children"].as_array().cloned();
            let moving = moving.unwrap_or_default().into_iter();
            moving
                .filter(|div| div["children"][0]["mv"].is_array())
                .count()
        };
        answer("", 0, 0.0);
        assert_eq!(answer("on", 0, 1.0), crate::MAX_CSS_GLIDES);
        assert_eq!(answer("on", 60, 1.04), 4);
    }

    #[test]
    fn many_moving_elements_never_make_the_answer_too_large() {
        let shadows = vec!["1px 2px 3px 4px red"; 16].join(",");
        let css = format!("{CSS} p {{ box-shadow: {shadows}; }}");
        let styles = Styles::new(&[("a.css", &css)]).expect("styles");
        let mut moves = Moves::default();
        let mut answer = |class: &str, now| {
            let one = |at: usize| {
                let look = json!({"style": {"margin-top": format!("{at}px")}});
                let words = json!({"type": "p", "props": look, "children": ["x"]});
                json!({"type": "div", "props": {"className": class}, "children": [words]})
            };
            let page = json!({"type": "main", "props": {}, "children": (0..300).map(one).collect::<Vec<_>>()});
            let around = Surroundings::default();
            style_after(&styles, &page, &around, Some((&mut moves, now))).expect("tree")
        };
        answer("", 0.0);
        let size = answer("on", 1.0).to_string().len();
        assert!(size < crate::MAX_WORKER_RESPONSE_BYTES / 2, "{size}");
    }
}
