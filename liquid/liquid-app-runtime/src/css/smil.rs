use crate::MAX_KEYFRAME_STEPS;
use kurbo::{BezPath, PathEl, Point};
use serde_json::{Map, Value as Json, json};
use std::fmt::Write as _;

pub const ELEMENTS: &[&str] = &["animate", "animateTransform", "animateMotion"];
const NEXT: f64 = 1e-5;
const FLAT: f64 = 1000.0;
const UNKNOWN: &[(&str, &str)] = &[
    ("end", "use dur and repeatCount"),
    ("min", "use dur and repeatCount"),
    ("max", "use dur and repeatCount"),
    ("repeatDur", "use repeatCount"),
    ("by", "use to or values"),
    ("accumulate", "write each value"),
];

type Props = Map<String, Json>;

struct Steps(Vec<(f64, String)>);

impl Steps {
    fn add(&mut self, time: f64, look: String) -> Result<(), String> {
        let held = self.0.last();
        if held.is_some_and(|(before, held)| *held == look && time <= before + NEXT) {
            return Ok(());
        }
        if self.0.len() == MAX_KEYFRAME_STEPS {
            return Err(format!(
                "a movement takes more than {MAX_KEYFRAME_STEPS} steps; make its path or values simpler"
            ));
        }
        self.0.push((time, look));
        Ok(())
    }
}

fn apart(steps: &mut [(f64, String)]) {
    let mut least = 0.0;
    for (time, _) in steps.iter_mut() {
        *time = time.max(least);
        least = *time + NEXT;
    }
    let mut most = 1.0;
    for (time, _) in steps.iter_mut().rev() {
        *time = time.min(most);
        most = *time - NEXT;
    }
}

pub struct Moves {
    pub rule: String,
    pub animation: String,
    pub target: Option<String>,
}

struct Keys {
    times: Vec<f64>,
    eases: Vec<String>,
}

pub fn moves(kind: &str, props: &Props, name: &str) -> Result<Moves, String> {
    let given = |name: &str| props.get(name).and_then(Json::as_str).map(str::trim);
    let problem = |name: &str, hint: &str| Err(format!("<{kind}> takes no {name}; {hint}"));
    for (name, hint) in UNKNOWN {
        if given(name).is_some_and(|value| value != "none") {
            return problem(name, hint);
        }
    }
    if given("additive").is_some_and(|value| value != "replace") {
        return problem("additive=\"sum\"", "put a <g> around and move that");
    }
    let clock =
        |name: &str| given(name).map(|value| seconds(value).ok_or((name.to_owned(), value)));
    let wrong = |(name, value)| format!("{name}=\"{value}\" is no time such as 2s or 300ms");
    let start = clock("begin").transpose().map_err(wrong)?.unwrap_or(0.0);
    let length = clock("dur").transpose().map_err(wrong)?;
    let length = length.filter(|length| *length > 0.0);
    let length = length.ok_or_else(|| format!("<{kind}> needs a dur above 0, such as 2s"))?;
    let count = match given("repeatCount") {
        None => "1".to_owned(),
        Some("indefinite") => "infinite".to_owned(),
        Some(count) => match count.parse::<f64>() {
            Ok(count) if count > 0.0 && count.is_finite() => count.to_string(),
            _ => return problem("such repeatCount", "write a number above 0 or indefinite"),
        },
    };
    let fill = match given("fill") {
        Some("freeze") => "forwards",
        _ => "none",
    };
    let mut steps = match kind {
        "animateMotion" => motion(props)?,
        _ => values(kind, props)?,
    };
    apart(&mut steps.0);
    let mut rule = format!("@keyframes {name} {{");
    for (at, look) in steps.0 {
        let _ = write!(rule, " {:.4}% {{ {look} }}", at * 100.0);
    }
    rule += " }";
    Ok(Moves {
        rule,
        animation: format!("{name} {length}s linear {start}s {count} {fill}"),
        target: given("href").map(|link| link.trim_start_matches('#').to_owned()),
    })
}

fn seconds(text: &str) -> Option<f64> {
    if text.contains(':') {
        return clock(text);
    }
    let units = [
        ("ms", 0.001),
        ("min", 60.0),
        ("s", 1.0),
        ("h", 3600.0),
        ("", 1.0),
    ];
    let (number, by) = units
        .iter()
        .find_map(|(unit, by)| Some((text.strip_suffix(unit)?, by)))?;
    let value = number.parse::<f64>().ok()? * by;
    value.is_finite().then_some(value)
}

fn clock(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.split(':').collect();
    let (hours, minutes, seconds) = match parts[..] {
        [minutes, seconds] => ("00", minutes, seconds),
        [hours, minutes, seconds] => (hours, minutes, seconds),
        _ => return None,
    };
    let plain = |text: &str| text.chars().all(|c| c.is_ascii_digit());
    let (whole, part) = seconds.split_once('.').unwrap_or((seconds, "0"));
    let short = [minutes, whole].iter().all(|text| text.len() == 2);
    if !short || hours.len() < 2 || ![hours, minutes, whole, part].into_iter().all(plain) {
        return None;
    }
    let [hours, minutes, seconds] = [hours, minutes, seconds].map(|text| text.parse::<f64>().ok());
    let (minutes, seconds) = (minutes?, seconds?);
    let value = hours? * 3600.0 + minutes * 60.0 + seconds;
    (minutes < 60.0 && seconds < 60.0 && value.is_finite()).then_some(value)
}

fn listed<'p>(props: &'p Props, name: &str) -> Option<Vec<&'p str>> {
    let text = props.get(name)?.as_str()?.trim();
    Some(
        text.trim_end_matches(';')
            .split(';')
            .map(str::trim)
            .collect(),
    )
}

fn fractions(props: &Props, name: &str) -> Result<Option<Vec<f64>>, String> {
    let read = |part: &str| {
        part.parse::<f64>()
            .ok()
            .filter(|part| (0.0..=1.0).contains(part))
    };
    let parts = listed(props, name).map(|parts| parts.into_iter().map(read).collect());
    match parts {
        Some(None) => Err(format!(
            "{name} takes numbers from 0 to 1 with ; between them"
        )),
        Some(Some(parts)) => Ok(Some(parts)),
        None => Ok(None),
    }
}

fn keys(props: &Props, count: usize) -> Result<Keys, String> {
    let mode = props.get("calcMode").and_then(Json::as_str);
    let held = mode == Some("discrete");
    let spans = if held { count } else { count - 1 };
    let even = || {
        (0..count)
            .map(|at| at as f64 / spans.max(1) as f64)
            .collect()
    };
    let times: Vec<f64> = fractions(props, "keyTimes")?.unwrap_or_else(even);
    let ends = times.first() == Some(&0.0) && (held || times.last() == Some(&1.0));
    if times.len() != count || !ends || !times.is_sorted() {
        return Err(format!(
            "keyTimes needs {count} rising numbers that start with 0{}",
            if held { "" } else { " and end with 1" }
        ));
    }
    let eases = match mode {
        Some("spline") => listed(props, "keySplines")
            .filter(|curves| curves.len() + 1 == count)
            .ok_or("calcMode=\"spline\" needs one curve of keySplines between two values")?
            .iter()
            .map(|curve| {
                let numbers: Vec<&str> = parts(curve).collect();
                format!("cubic-bezier({})", numbers.join(", "))
            })
            .collect(),
        Some("discrete") => vec!["step-end".to_owned(); count],
        _ => Vec::new(),
    };
    Ok(Keys { times, eases })
}

fn parts(text: &str) -> impl Iterator<Item = &str> {
    let parts = text.split(|c: char| c == ',' || c.is_whitespace());
    parts.filter(|part| !part.is_empty())
}

fn values(kind: &str, props: &Props) -> Result<Steps, String> {
    let text = |name: &str| props.get(name).and_then(Json::as_str);
    let from = text("from");
    let values = match (listed(props, "values"), text("to")) {
        (Some(values), _) => values,
        (None, Some(to)) => [from, Some(to)].into_iter().flatten().collect(),
        (None, None) => return Err(format!("<{kind}> needs values, or from and to")),
    };
    let name = match (kind, text("attributeName")) {
        ("animateTransform", _) => "transform",
        (_, Some(name)) => name,
        (_, None) => return Err(format!("<{kind}> needs attributeName")),
    };
    if values.iter().any(|value| value.contains(['{', '}', ';'])) || name.contains([':', '{']) {
        return Err(format!("the values of <{kind}> are not readable"));
    }
    if text("calcMode") == Some("paced") && values.len() > 2 {
        return Err("calcMode=\"paced\" is for <animateMotion>; write keyTimes".into());
    }
    let looks = values.iter().map(|value| match kind {
        "animateTransform" => turned(text("type").unwrap_or("translate"), value),
        _ => Ok((*value).to_owned()),
    });
    let looks: Vec<String> = looks.collect::<Result<_, _>>()?;
    if looks.len() == 1 && text("values").is_none() {
        return Ok(Steps(vec![(1.0, format!("{name}: {}", looks[0]))]));
    }
    let Keys { times, eases } = keys(props, looks.len())?;
    let mut steps = Steps(Vec::new());
    for (at, look) in looks.iter().enumerate() {
        let ease = eases
            .get(at)
            .map(|ease| format!("; animation-timing-function: {ease}"));
        let look = format!("{name}: {look}{}", ease.unwrap_or_default());
        steps.add(times[at], look)?;
    }
    if let (Some("discrete"), Some(last)) = (text("calcMode"), looks.last())
        && times.last() < Some(&1.0)
    {
        steps.add(1.0, format!("{name}: {last}"))?;
    }
    Ok(steps)
}

fn turned(kind: &str, value: &str) -> Result<String, String> {
    let numbers: Option<Vec<f64>> = parts(value).map(|part| part.parse().ok()).collect();
    let numbers = numbers.unwrap_or_default();
    Ok(match (kind, &numbers[..]) {
        ("translate", [x]) => format!("translate({x}px, 0px)"),
        ("translate", [x, y]) => format!("translate({x}px, {y}px)"),
        ("scale", [by]) => format!("scale({by}, {by})"),
        ("scale", [x, y]) => format!("scale({x}, {y})"),
        ("rotate", [by]) => format!("rotate({by}deg)"),
        ("rotate", [by, x, y]) => {
            format!(
                "translate({x}px, {y}px) rotate({by}deg) translate({}px, {}px)",
                -x, -y
            )
        }
        ("skewX" | "skewY", [by]) => format!("{kind}({by}deg)"),
        _ => return Err(format!("\"{value}\" is no {kind} of <animateTransform>")),
    })
}

struct Line {
    from: Point,
    to: Point,
    start: f64,
    end: f64,
}

fn lines(path: &str) -> Result<Vec<Line>, String> {
    let path =
        BezPath::from_svg(path).map_err(|_| "the path of <animateMotion> is not readable")?;
    let size = kurbo::Shape::bounding_box(&path).size();
    let fine = (size.width.max(size.height) / FLAT).max(1e-6);
    let (mut made, mut at, mut first, mut far) = (Vec::new(), Point::ZERO, Point::ZERO, 0.0);
    kurbo::flatten(&path, fine, |part| {
        let to = match part {
            PathEl::MoveTo(to) => {
                (at, first) = (to, to);
                return;
            }
            PathEl::LineTo(to) => to,
            _ => first,
        };
        let length = at.distance(to);
        if length > 0.0 {
            made.push(Line {
                from: at,
                to,
                start: far,
                end: far + length,
            });
            far += length;
        }
        at = to;
    });
    match far > 0.0 && far.is_finite() {
        true => Ok(made),
        false => Err("the path of <animateMotion> has no length".into()),
    }
}

fn motion(props: &Props) -> Result<Steps, String> {
    let text = |name: &str| props.get(name).and_then(Json::as_str).map(str::trim);
    let path = text("path").ok_or("<animateMotion> needs path, such as \"M0 0 H20\"")?;
    let lines = lines(path)?;
    let whole = lines.last().map_or(0.0, |line| line.end);
    let points = fractions(props, "keyPoints")?.unwrap_or_else(|| vec![0.0, 1.0]);
    let Keys { times, eases } = match text("keyPoints") {
        None if text("calcMode") == Some("discrete") => {
            return Err(
                "calcMode=\"discrete\" in <animateMotion> needs keyPoints, such as \"0;0.5;1\""
                    .into(),
            );
        }
        None => Keys {
            times: vec![0.0, 1.0],
            eases: Vec::new(),
        },
        Some(_) => keys(props, points.len())?,
    };
    if text("calcMode") == Some("spline") {
        return Err("calcMode=\"spline\" is not supported in <animateMotion>; use linear".into());
    }
    let turn = match text("rotate") {
        None | Some("0") => None,
        Some("auto") => Some(0.0),
        Some("auto-reverse") => Some(180.0),
        Some(_) => return Err("rotate in <animateMotion> is auto or auto-reverse".into()),
    };
    let look = |line: &Line, far: f64| {
        let at = line
            .from
            .lerp(line.to, (far - line.start) / (line.end - line.start));
        let mut look = format!("translate: {:.3}px {:.3}px", at.x, at.y);
        if let Some(turn) = turn {
            let along = (line.to - line.from).atan2().to_degrees() + turn;
            let _ = write!(look, "; rotate: {along:.3}deg");
        }
        look
    };
    let over = |far: f64| {
        let line = lines.partition_point(|line| line.end < far);
        let line = &lines[line.min(lines.len() - 1)];
        look(line, far.min(line.end))
    };
    let mut steps = Steps(Vec::new());
    if !eases.is_empty() {
        for (time, point) in times.iter().zip(&points) {
            let look = over(point * whole);
            steps.add(
                *time,
                format!("{look}; animation-timing-function: step-end"),
            )?;
        }
        if let (Some(point), true) = (points.last(), times.last() < Some(&1.0)) {
            steps.add(1.0, over(point * whole))?;
        }
        return Ok(steps);
    }
    for (span, ends) in times.windows(2).zip(points.windows(2)) {
        let (from, to) = (ends[0] * whole, ends[1] * whole);
        let back = to < from;
        let (low, high) = if back { (to, from) } else { (from, to) };
        let first = lines.partition_point(|line| line.end <= low);
        let last = lines.partition_point(|line| line.start < high);
        if low >= high || first >= last {
            for time in [span[0], span[1]] {
                steps.add(time, over(from))?;
            }
            continue;
        }
        let mut crossed = lines[first..last].iter();
        while let Some(line) = if back {
            crossed.next_back()
        } else {
            crossed.next()
        } {
            let (enter, leave) = (line.start.max(low), line.end.min(high));
            for far in if back { [leave, enter] } else { [enter, leave] } {
                let time = span[0] + (span[1] - span[0]) * (far - from) / (to - from);
                steps.add(time, look(line, far))?;
            }
        }
    }
    Ok(steps)
}

pub fn moved(root: &mut Json, target: Option<&str>, animation: &str) -> bool {
    let named = |node: &Json| target.is_none_or(|id| node["props"]["id"] == id);
    if named(root) {
        let style = &mut root["props"]["style"];
        if !style.is_object() {
            *style = json!({});
        }
        let held = style["animation"].as_str().map(|held| format!("{held}, "));
        style["animation"] = json!(held.unwrap_or_default() + animation);
        return true;
    }
    let children = root["children"].as_array_mut().into_iter().flatten();
    children
        .filter(|child| child.is_object())
        .any(|child| moved(child, target, animation))
}
