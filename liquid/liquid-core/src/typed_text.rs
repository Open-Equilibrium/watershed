use crate::database::valid_date;
use crate::{Cell, NumberFormat, NumberStyle, Outside};

const MAX_DIGITS: usize = 15;
const LONGEST_MOMENT: usize = 80;
const DAY_ONE: i64 = 25_569;
const ENGLISH_MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const MARKS: [&str; 5] = ["x", "✓", "✔", "☑", "☒"];
const SYMBOLS: [(&str, &str); 8] = [
    ("€", "EUR"),
    ("£", "GBP"),
    ("¥", "JPY"),
    ("₹", "INR"),
    ("₩", "KRW"),
    ("₺", "TRY"),
    ("₽", "RUB"),
    ("₪", "ILS"),
];
const CODES: [&str; 30] = [
    "AUD", "BRL", "CAD", "CHF", "CNY", "CZK", "DKK", "EUR", "GBP", "HKD", "HUF", "ILS", "INR",
    "JPY", "KRW", "MXN", "NOK", "NZD", "PLN", "RON", "RUB", "SAR", "SEK", "SGD", "THB", "TRY",
    "TWD", "UAH", "USD", "ZAR",
];
const DOLLARS: [&str; 8] = ["AUD", "CAD", "HKD", "MXN", "NZD", "SGD", "TWD", "USD"];
const ANSWERS: [(&str, [&str; 2], [&str; 2]); 15] = [
    ("en", ["yes", "true"], ["no", "false"]),
    ("cs", ["ano", "pravda"], ["ne", "nepravda"]),
    ("da", ["ja", "sand"], ["nej", "falsk"]),
    ("de", ["ja", "wahr"], ["nein", "falsch"]),
    ("es", ["sí", "verdadero"], ["no", "falso"]),
    ("fr", ["oui", "vrai"], ["non", "faux"]),
    ("it", ["sì", "vero"], ["no", "falso"]),
    ("ja", ["はい", "真"], ["いいえ", "偽"]),
    ("nb", ["ja", "sann"], ["nei", "usann"]),
    ("nl", ["ja", "waar"], ["nee", "onwaar"]),
    ("pl", ["tak", "prawda"], ["nie", "fałsz"]),
    ("pt", ["sim", "verdadeiro"], ["não", "falso"]),
    ("sv", ["ja", "sant"], ["nej", "falskt"]),
    ("tr", ["evet", "doğru"], ["hayır", "yanlış"]),
    ("zh", ["是", "真"], ["否", "假"]),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub decimal: char,
    pub group: char,
    pub day_first: bool,
    pub currency: String,
    pub language: String,
    pub months: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Given {
    pub text: String,
    pub exact: Option<f64>,
    pub own: Option<Cell>,
    pub currency: Option<String>,
    pub outside: Option<Outside>,
}

impl Given {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub(crate) fn number(number: f64, format: &NumberFormat, region: &Region) -> Self {
        Self {
            text: region.shown(number, format),
            exact: None,
            own: number.is_finite().then_some(Cell::Number(number)),
            currency: match &format.style {
                NumberStyle::Currency(code) => Some(code.clone()),
                _ => None,
            },
            outside: None,
        }
    }

    pub(crate) fn own_number(&self) -> Option<f64> {
        match self.own {
            Some(Cell::Number(number)) if number.is_finite() => Some(number),
            _ => None,
        }
    }

    pub(crate) fn filled(&self) -> Option<&str> {
        let text = self.text.trim();
        (!text.is_empty()).then_some(text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) decimal: char,
    group: char,
    pub(crate) day_first: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TypedNumber {
    pub(crate) number: f64,
    pub(crate) style: NumberStyle,
    pub(crate) decimals: u8,
    pub(crate) grouped: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tick {
    Said(bool),
    Mark,
}

impl Tick {
    pub(crate) fn ticked(self) -> bool {
        self != Self::Said(false)
    }
}

impl Order {
    fn numbers(self) -> [Self; 2] {
        let (decimal, group) = match self.decimal {
            ',' => ('.', ','),
            _ => (',', '.'),
        };
        [
            self,
            Self {
                decimal,
                group,
                ..self
            },
        ]
    }
}

pub fn rounded_number(number: f64, decimals: u8) -> f64 {
    let scale = 10_f64.powi(i32::from(decimals));
    let scaled = number * scale;
    if !scaled.is_finite() || scaled.fract() == 0.0 {
        return number + 0.0;
    }
    let corrected = crate::formula::round15(scaled);
    let nearest = if corrected.fract().abs() == 0.5 {
        corrected
    } else {
        scaled
    };
    nearest.round() / scale + 0.0
}

impl Region {
    pub(crate) fn number_orders(&self) -> [Order; 2] {
        self.order().numbers()
    }

    pub(crate) fn day_orders(&self) -> [Order; 2] {
        let own = self.order();
        let other = Order {
            day_first: !own.day_first,
            ..own
        };
        [own, other]
    }

    fn order(&self) -> Order {
        Order {
            decimal: self.decimal,
            group: self.group,
            day_first: self.day_first,
        }
    }

    fn currency(&self, sign: &str) -> Option<String> {
        if sign == "$" {
            let own = DOLLARS.contains(&self.currency.as_str());
            return Some(if own { self.currency.as_str() } else { "USD" }.into());
        }
        let known = SYMBOLS.iter().find(|(symbol, _)| *symbol == sign);
        let code = known.map(|(_, code)| *code);
        let code = code.or_else(|| CODES.into_iter().find(|code| *code == sign));
        code.map(str::to_owned)
    }

    fn month(&self, name: &str) -> Option<u32> {
        let name = name.trim_end_matches('.').to_lowercase();
        let at = |found: usize| (found % 12) as u32 + 1;
        let own = self
            .months
            .iter()
            .position(|month| month.trim_end_matches('.').to_lowercase() == name);
        let english = || {
            ENGLISH_MONTHS.iter().position(|month| {
                *month == name || month[..3] == *name || name == "sept" && month.starts_with("sept")
            })
        };
        own.or_else(english).map(at)
    }

    pub(crate) fn tick(&self, text: &str) -> Option<Tick> {
        let said = text.to_lowercase();
        let turkish = text.replace('I', "ı").replace('İ', "i").to_lowercase();
        if MARKS.contains(&said.as_str()) {
            return Some(Tick::Mark);
        }
        ANSWERS
            .iter()
            .filter(|(language, ..)| *language == "en" || *language == self.language)
            .find_map(|(language, yes, no)| {
                let said = match *language {
                    "tr" => turkish.as_str(),
                    _ => said.as_str(),
                };
                let yes = yes.contains(&said);
                (yes || no.contains(&said)).then_some(Tick::Said(yes))
            })
    }

    pub(crate) fn written(&self, number: f64, format: &NumberFormat) -> String {
        let percent = format.style == NumberStyle::Percent;
        let currency = matches!(format.style, NumberStyle::Currency(_)).then_some(2);
        let decimals = format.decimals.or(currency);
        let number = decimals.map_or(number, |places| {
            rounded_number(number, places + if percent { 2 } else { 0 })
        });
        let shown = match percent {
            true => format!("{number}e2").parse().unwrap_or(number),
            false => number,
        };
        let text = match decimals {
            Some(decimals) => format!("{shown:.*}", usize::from(decimals)),
            None => format!("{shown}"),
        };
        let text = text.replace('.', &self.decimal.to_string());
        if percent { format!("{text}%") } else { text }
    }

    pub(crate) fn shown(&self, number: f64, format: &NumberFormat) -> String {
        let digits = match number.fract() == 0.0 {
            true => format!("{:e}", number.abs()),
            false => format!("{:.*e}", MAX_DIGITS - 1, number.abs()),
        };
        self.spelled(number, &digits, format)
    }

    pub(crate) fn whole(&self, number: f64, format: &NumberFormat) -> String {
        self.spelled(number, &format!("{:e}", number.abs()), format)
    }

    fn spelled(&self, number: f64, digits: &str, format: &NumberFormat) -> String {
        let (sign, percent, least) = match &format.style {
            NumberStyle::Plain | NumberStyle::Address(_) => (String::new(), false, 0),
            NumberStyle::Percent => (String::new(), true, 0),
            NumberStyle::Currency(code) => (self.sign_of(code), false, 2),
        };
        let least = format.decimals.map_or(least, usize::from);
        let (whole, decimals) = placed(digits, if percent && number != 0.0 { 2 } else { 0 });
        let mut told = String::new();
        if number < 0.0 {
            told.push('-');
        }
        told.push_str(&sign);
        for (at, digit) in whole.chars().enumerate() {
            if format.thousands && at > 0 && (whole.len() - at).is_multiple_of(3) {
                told.push(self.group);
            }
            told.push(digit);
        }
        if !decimals.is_empty() || least > 0 {
            told.push(self.decimal);
            told.push_str(&format!("{decimals:0<least$}"));
        }
        if percent {
            told.push('%');
        }
        told
    }

    fn sign_of(&self, code: &str) -> String {
        let mut signs = SYMBOLS.iter().map(|(sign, _)| *sign).chain(["$"]);
        let sign = signs.find(|sign| self.currency(sign).as_deref() == Some(code));
        sign.map_or_else(|| format!("{code} "), str::to_owned)
    }

    pub(crate) fn percent_input(
        &self,
        field: &crate::Field,
        given: &Given,
        order: Order,
    ) -> Option<Given> {
        (field.kind == crate::FieldKind::Number
            && field.format.style == NumberStyle::Percent
            && given.own.is_none()
            && given.exact.is_none()
            && self.number(given, order)?.style == NumberStyle::Plain)
            .then(|| Given::text(format!("{}%", given.text.trim())))
    }

    pub(crate) fn number(&self, given: &Given, order: Order) -> Option<TypedNumber> {
        let text = given.filled()?;
        let read = self.number_in(text, order);
        let Some(exact) = given.exact.filter(|exact| exact.is_finite()) else {
            return read;
        };
        if let Some(read) = read.filter(|read| shows(read, exact)) {
            return Some(TypedNumber {
                number: exact,
                ..read
            });
        }
        scientific(text).then_some(TypedNumber {
            number: exact,
            style: NumberStyle::Plain,
            decimals: 0,
            grouped: None,
        })
    }

    fn number_in(&self, text: &str, order: Order) -> Option<TypedNumber> {
        let (mut negative, mut rest) = unsigned(text);
        let mut style = NumberStyle::Plain;
        if let Some(left) = rest.strip_suffix('%') {
            style = NumberStyle::Percent;
            rest = left.trim_end();
        } else {
            let first = rest.find(|it: char| it.is_ascii_digit() || "-−.,".contains(it))?;
            let last = rest.rfind(|it: char| it.is_ascii_digit())?;
            let (before, after) = (rest[..first].trim(), rest[last + 1..].trim());
            let sign = match (before, after) {
                ("", "") => None,
                (sign, "") | ("", sign) => Some(self.currency(sign)?),
                _ => return None,
            };
            rest = &rest[first..=last];
            if let Some(code) = sign {
                style = NumberStyle::Currency(code);
                if !negative {
                    (negative, rest) = unsigned(rest);
                }
            }
        }
        let power = if style == NumberStyle::Percent { -2 } else { 0 };
        let (number, decimals, grouped) = digits(rest, order, power)?;
        Some(TypedNumber {
            number: if negative { -number } else { number },
            style,
            decimals,
            grouped,
        })
    }

    pub(crate) fn day(&self, given: &Given, order: Order, short_years: bool) -> Option<String> {
        let text = given.filled()?;
        let read = self.day_in(text, order, short_years)?;
        let Some(exact) = given.exact else {
            return Some(read);
        };
        let other = Order {
            day_first: !order.day_first,
            ..order
        };
        let exactly = |day: &String| serial(day) == Some(exact.floor() as i64);
        let other = self.day_in(text, other, short_years).filter(exactly);
        Some(if exactly(&read) {
            read
        } else {
            other.unwrap_or(read)
        })
    }

    pub fn typed_date(
        &self,
        text: &str,
        held: Option<&str>,
        moved: Option<&str>,
    ) -> Option<String> {
        let today = crate::zone::now();
        let today = &today[..10];
        let text = text.trim();
        let (text, zone) = match text.strip_suffix(']').and_then(|s| s.rsplit_once('[')) {
            Some((day, zone)) => (day.trim(), Some(zone)),
            None => (text, None),
        };
        let bare = format!(" {text}");
        let time = split_time(&bare);
        let day = time.as_ref().map_or(text, |(date, _)| date.trim());
        let day = match (moved, day) {
            (Some(day), _) => day.to_owned(),
            (_, "") if time.is_some() => held.and_then(|s| s.get(..10)).unwrap_or(today).to_owned(),
            _ if day.eq_ignore_ascii_case("today") => today.to_owned(),
            _ if day.eq_ignore_ascii_case("tomorrow") => {
                crate::chart_axis::date_of(crate::chart_axis::day_of(today) + 1)
            }
            _ => self.day_in(day, self.order(), false).or_else(|| {
                let gap = day.chars().find(|c| !c.is_alphanumeric())?;
                self.day_in(&format!("{day}{gap}{}", &today[..4]), self.order(), false)
            })?,
        };
        let Some((_, time)) = time else {
            return (zone.is_none() && valid_date(&day)).then_some(day);
        };
        let zone = zone.or_else(|| held?.strip_suffix(']')?.split_once('[').map(|p| p.1));
        let place = zone.map_or_else(crate::device_zone, str::to_owned);
        crate::stored_date(&format!("{day}T{time}[{place}]"))
    }

    fn day_in(&self, text: &str, order: Order, short_years: bool) -> Option<String> {
        if text.contains(':')
            && let Ok(instant) = text.parse::<jiff::Timestamp>()
        {
            return crate::zone::local_date(instant);
        }
        if text.contains('[') {
            return crate::stored_date(text);
        }
        if let Some((date, time)) = split_time(text) {
            let day = self.day_in(date, order, short_years)?;
            return crate::stored_date(&format!("{day}T{time}"));
        }
        let (parts, dotted) = parts(text)?;
        let year = |part: &str| match (part.len(), part.parse::<u32>()) {
            (4, Ok(year)) if year >= 1_000 => Some(year),
            (2, Ok(year)) if short_years => Some(if year < 50 { 2_000 } else { 1_900 } + year),
            _ => None,
        };
        let small = |part: &str| {
            (part.len() <= 2)
                .then(|| part.parse::<u32>().ok())
                .flatten()
        };
        let [a, b, c] = parts.map(|part| part);
        let (year, month, day) = if let Some(month) = self.month(a) {
            (year(c)?, month, small(b)?)
        } else if let Some(month) = self.month(b) {
            match a.len() {
                4 => (year(a)?, month, small(c)?),
                _ => (year(c)?, month, small(a)?),
            }
        } else if a.len() == 4 {
            (year(a)?, small(b)?, small(c)?)
        } else if dotted || order.day_first {
            (year(c)?, small(b)?, small(a)?)
        } else {
            (year(c)?, small(a)?, small(b)?)
        };
        let day = format!("{year:04}-{month:02}-{day:02}");
        valid_date(&day).then_some(day)
    }
}

fn parts(text: &str) -> Option<([&str; 3], bool)> {
    let word = |it: char| it.is_alphanumeric();
    let mut found = Vec::new();
    let mut between = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(|it| !word(it)).unwrap_or(rest.len());
        let gap = rest[end..].find(word).map_or(rest.len(), |at| end + at);
        if end == 0 || found.len() == 3 {
            return None;
        }
        found.push(&rest[..end]);
        between.push(rest[end..gap].trim());
        rest = &rest[gap..];
    }
    let parts: [&str; 3] = found.try_into().ok()?;
    let [first, second, last] = between.try_into().ok()?;
    if !last.is_empty() && last != "." {
        return None;
    }
    let number = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let named = parts.iter().filter(|part| !number(part)).count();
    let fits = match named {
        0 => first == second && ["-", "/", "."].contains(&first) && last.is_empty(),
        1 => [first, second]
            .iter()
            .all(|gap| ["", "-", ".", ","].contains(gap)),
        _ => false,
    };
    fits.then_some((parts, first == "."))
}

pub(crate) fn split_time(text: &str) -> Option<(&str, String)> {
    if text.len() > LONGEST_MOMENT {
        return None;
    }

    text.match_indices([' ', 'T']).find_map(|(at, _)| {
        let raw = text[at + 1..].trim();
        let clock = raw.to_ascii_lowercase();
        let am = clock.ends_with("am");
        let pm = clock.ends_with("pm");
        let mut parts = clock
            .trim_end_matches("am")
            .trim_end_matches("pm")
            .trim()
            .split(':');
        let mut hour = parts.next()?.parse::<u8>().ok()?;
        let minute = match parts.next() {
            Some(two) if two.len() == 2 => two.parse::<u8>().ok()?,
            None if am || pm => 0,
            _ => return None,
        };
        if minute >= 60
            || hour >= 24
            || parts
                .next()
                .is_some_and(|s| !matches!(s.parse::<f64>(),Ok(n) if (0.0..61.0).contains(&n)))
            || parts.next().is_some()
        {
            return None;
        }
        if am || pm {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + 12 * u8::from(pm);
        }
        Some((
            text[..at].trim_end_matches(','),
            format!("{hour:02}:{minute:02}"),
        ))
    })
}

fn placed(digits: &str, power: i32) -> (String, String) {
    let Some((digits, at)) = digits.split_once('e') else {
        return (digits.to_owned(), String::new());
    };
    let digits = digits.replace('.', "");
    let point = at.parse::<i32>().unwrap_or_default() + power + 1;
    let before = usize::try_from(point).unwrap_or_default();
    let zeros = "0".repeat(usize::try_from(-point).unwrap_or_default());
    let (whole, decimals) = digits.split_at(before.min(digits.len()));
    let decimals = format!("{zeros}{decimals}");
    let whole = match before {
        0 => "0".to_owned(),
        _ => format!("{whole:0<before$}"),
    };
    (whole, decimals.trim_end_matches('0').to_owned())
}

fn unsigned(text: &str) -> (bool, &str) {
    match text.strip_prefix(['-', '−']) {
        Some(rest) => (true, rest.trim_start()),
        None => (false, text),
    }
}

fn scientific(text: &str) -> bool {
    let digits = text.trim_start_matches(['-', '−']);
    let Some((number, power)) = digits.split_once(['E', 'e']) else {
        return !text.is_empty() && text.bytes().all(|byte| byte == b'#');
    };
    let whole = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let mut parts = number.splitn(2, ['.', ',']);
    let number = parts.next().is_some_and(whole) && parts.next().is_none_or(whole);
    number && power.strip_prefix(['+', '-']).is_some_and(whole)
}

pub fn typed_number(text: &str, signs: &[&str], symbols: [char; 2], percent: bool) -> ReadNumber {
    let marks = ['\u{200e}', '\u{200f}', '\u{61c}'];
    let text = text.replace(marks, "");
    let (mut negative, mut rest) = unsigned(text.trim());
    let mut signs = signs.iter().filter(|sign| !sign.is_empty());
    let bare = |sign: &&str| rest.strip_prefix(*sign).or(rest.strip_suffix(*sign));
    let percent = percent || rest.ends_with('%');
    if let Some(left) = rest.strip_suffix('%').or_else(|| signs.find_map(bare)) {
        rest = left.trim();
        if !negative {
            (negative, rest) = unsigned(rest);
        }
    }
    let [decimal, group] = symbols;
    let order = Order {
        decimal,
        group,
        day_first: false,
    };
    let leading;
    if rest.starts_with([decimal, '.', ',']) {
        leading = format!("0{rest}");
        rest = &leading;
    }
    let read = |mut order: Order| {
        if !matches!(order.decimal, '.' | ',') && !rest.contains(order.decimal) {
            order.decimal = '.';
        }
        if rest.contains(' ') {
            order.group = ' ';
        }
        spelled(rest, order)
    };
    let Some((whole, decimals, _)) = order.numbers().into_iter().find_map(read) else {
        return ReadNumber::Unclear;
    };
    let counted = format!("{whole}{}", decimals.unwrap_or_default());
    match number_of(&whole, decimals, if percent { -2 } else { 0 }) {
        Some(read) if comes_back(read, &counted) => {
            ReadNumber::Number(if negative { -read } else { read })
        }
        _ => ReadNumber::TooPrecise,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReadNumber {
    Number(f64),
    Unclear,
    TooPrecise,
}

fn number_of(whole: &str, decimals: Option<&str>, power: i32) -> Option<f64> {
    let decimals = decimals.unwrap_or("0");
    format!("{whole}.{decimals}e{power}").parse().ok()
}

fn spelled(text: &str, order: Order) -> Option<(String, Option<&str>, bool)> {
    let (whole, decimals) = match text.split_once(order.decimal) {
        Some((whole, decimals)) => (whole, Some(decimals)),
        None => (text, None),
    };
    let spaced = |it: char| it == '\u{a0}' || it == '\u{202f}' || it == '’' || it == '\'';
    let group = |it: char| match it {
        '.' => order.decimal == ',',
        ' ' if spaced(order.group) || decimals.is_some() => true,
        _ => it == order.group || spaced(it),
    };
    let mut separators = whole.chars().filter(|it| !it.is_ascii_digit());
    let separator = separators.next();
    if separator.is_some_and(|first| !group(first) || separators.any(|next| next != first)) {
        return None;
    }
    let groups: Vec<&str> = separator.map_or_else(|| vec![whole], |it| whole.split(it).collect());
    let fits = groups[1..].iter().all(|group| group.len() == 3)
        && (groups.len() == 1 || (1..=3).contains(&groups[0].len()));
    let whole = groups.concat();
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let leading = whole.len() > 1 && whole.starts_with('0');
    let fits = fits && !leading && number(&whole) && decimals.is_none_or(number);
    fits.then_some((whole, decimals, groups.len() > 1))
}

fn digits(text: &str, order: Order, power: i32) -> Option<(f64, u8, Option<bool>)> {
    let (whole, decimals, grouped) = spelled(text, order)?;
    let shown = u8::try_from(decimals.map_or(0, str::len)).ok()?;
    let read = number_of(&whole, decimals, power)?;
    let counted = format!("{whole}{}", decimals.unwrap_or_default());
    if counted.trim_start_matches('0').len() > MAX_DIGITS
        && !(whole.len() <= MAX_DIGITS && comes_back(read, &counted))
    {
        return None;
    }
    let grouped = (whole.len() > 3).then_some(grouped);
    Some((read, shown, grouped))
}

fn comes_back(read: f64, digits: &str) -> bool {
    let told = format!("{read:e}").replace('.', "");
    let told = told.split_once('e').map_or("", |(told, _)| told);
    told.trim_matches('0') == digits.trim_matches('0')
}

pub(crate) fn exact_number(text: &str) -> Option<f64> {
    let whole = text.split_once('.').map_or(text, |(whole, _)| whole);
    if let Some((first, rest)) = whole.trim_start_matches(['+', '-']).split_once(',') {
        let number = |group: &str| group.bytes().all(|byte| byte.is_ascii_digit());
        let begins = (1..=3).contains(&first.len()) && number(first) && !first.starts_with('0');
        let mut groups = rest.split(',');
        if !begins || !groups.all(|group| group.len() == 3 && number(group)) {
            return None;
        }
    }
    let plain = whole.replace(',', "") + &text[whole.len()..];
    let said = plain.split(['e', 'E']).next()?.replace(['+', '-', '.'], "");
    let said = said.trim_matches('0');
    let number = plain.parse::<f64>().ok()?;
    let held = number.is_finite() && said.is_empty() == (number == 0.0);
    (held && said.len() <= MAX_DIGITS).then_some(number)
}

fn shows(read: &TypedNumber, exact: f64) -> bool {
    let places = match read.style {
        NumberStyle::Percent => i32::from(read.decimals) + 2,
        _ => i32::from(read.decimals),
    };
    let half = 0.5 * 10_f64.powi(-places);
    (read.number - exact).abs() <= half * (1.0 + 1e-9)
}

pub(crate) fn serial(day: &str) -> Option<i64> {
    let mut parts = crate::zone::written(day)
        .split('-')
        .map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    Some(crate::database_query::days_from_civil(year, month, day) + DAY_ONE)
}
