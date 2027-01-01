use std::fmt::Write as _;

const TERMS: &str = "bearer basic password passwd pwd token secret api_key api-key apikey authorization credential cookie access_key access-key private_key private-key passphrase";
const PREFIXES: &str =
    "sk- sk_live_ ghp_ gho_ ghu_ ghs_ ghr_ github_pat_ glpat- akia asia xoxb- xoxp- aiza";

fn mentions(lower: &str) -> bool {
    TERMS
        .split_ascii_whitespace()
        .chain(["api key", "access key", "private key"])
        .any(|word| lower.contains(word))
}

fn literal(value: &str) -> bool {
    let value = value.trim_start();
    if value.starts_with(['[', '{', '('])
        || value
            .split_once('(')
            .is_some_and(|(name, _)| name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    {
        return false;
    }
    let v = value
        .trim_start_matches(['\'', '"', '`'])
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches(['\'', '"', '`', ',', ';', '.']);
    !matches!(
        v,
        "" | "..." | "redacted" | "placeholder" | "null" | "default" | "***" | "xxx"
    ) && !v.starts_with(['$', '<'])
        && !v.starts_with("{{")
        && !(v.starts_with('%') && v.ends_with('%'))
}

fn environment_lookup(value: &str) -> bool {
    let value = value
        .trim_end()
        .strip_suffix(';')
        .unwrap_or(value.trim_end());
    let name = value.strip_prefix("process.env.").or_else(|| {
        let quoted = value
            .strip_prefix("os.getenv(")
            .and_then(|v| v.strip_suffix(')'))
            .or_else(|| value.strip_prefix("os.environ[")?.strip_suffix(']'))?;
        let quote = quoted.chars().next().filter(|q| matches!(q, '\'' | '"'))?;
        quoted.strip_prefix(quote)?.strip_suffix(quote)
    });
    name.is_some_and(|key| super::super::check_key(super::super::ValueKind::Env, key).is_ok())
}

fn assignment(lower: &str) -> bool {
    lower.match_indices(['=', ':']).any(|(i, sep)| {
        let before = lower[..i].trim_end().trim_end_matches(['\'', '"', '`']);
        let key = before
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'))
            .next()
            .unwrap_or("");
        let rest = &lower[i + 1..];
        let value = rest.trim_start();
        let value = &value[..value.floor_char_boundary(256)];
        let query = before
            .strip_suffix(key)
            .is_some_and(|s| s.ends_with(['?', '&']));
        if query && matches!(key, "key" | "sig" | "signature" | "auth" | "code") {
            return true;
        }
        if !mentions(key)
            && !["api key", "access key", "private key"]
                .iter()
                .any(|name| before.ends_with(name))
        {
            return false;
        }
        if sep == ":" {
            let annotation = matches!(
                value.split([',', ')']).next(),
                Some("str" | "int" | "bool" | "bytes")
            ) && value.contains([',', ')']);
            let prose = before.contains(char::is_whitespace)
                && ["the ", "a ", "an "]
                    .iter()
                    .any(|article| value.starts_with(article));
            if annotation || prose {
                return false;
            }
        }
        if key == "authorization"
            && let Some((scheme, rest)) = value.split_once(char::is_whitespace)
            && matches!(scheme, "bearer" | "basic")
        {
            return literal(rest.trim_start());
        }
        !(sep == "=" && environment_lookup(rest.trim_start())) && literal(value)
    })
}

fn opaque(word: &str) -> bool {
    let padded = word.ends_with('=') && word.len() >= 12;
    let word = word.trim_end_matches('=');
    if word.len() < 10 {
        return false;
    }
    if word.bytes().all(|c| c.is_ascii_hexdigit()) && matches!(word.len(), 40 | 64) {
        return false;
    }
    let mut chars = 0u128;
    for b in word.bytes() {
        chars |= 1u128 << b;
    }
    let digits = word.bytes().filter(u8::is_ascii_digit).count();
    let capitals = word.bytes().filter(u8::is_ascii_uppercase).count();
    let varied = chars.count_ones() >= 9;
    let letters = word.len() - digits;
    let camel = word
        .split(|c: char| !c.is_ascii_lowercase())
        .filter(|part| part.len() >= 3)
        .count()
        >= 3;
    varied
        && (padded && digits > 0 && capitals >= 2
            || word.len() >= 24
                && (digits >= 3 && letters >= 3
                    || !camel
                        && (digits > 0 && letters >= 3
                            || capitals >= 6 && letters - capitals >= 6)))
}

fn reference(word: &str) -> bool {
    let Some(path) = word.strip_prefix('@') else {
        return false;
    };
    let package = |part: &str| {
        !part.is_empty()
            && part.starts_with(|c: char| c.is_ascii_alphanumeric())
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    };
    !path.is_empty()
        && !path
            .split_once('/')
            .is_some_and(|(scope, name)| package(scope) && package(name))
}

fn doubtful_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let start = lower.trim_start();
    if line.chars().any(visible_text::hides)
        || ["paths:", "hooks:", "!`"]
            .iter()
            .any(|s| start.starts_with(s))
        || lower.contains("-----begin") && lower.contains("private key")
        || lower.split("://").skip(1).any(|s| {
            s.split(['/', '?', '#', ' ', '\t'])
                .next()
                .is_some_and(|host| host.contains('@'))
        })
        || lower.split("${").skip(1).any(|s| {
            s.split('}')
                .next()
                .and_then(|v| v.split_once(":-"))
                .is_some_and(|(_, v)| literal(v))
        })
        || assignment(&lower)
        || line
            .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '+' | '='))
            .flat_map(|part| part.split_inclusive('='))
            .any(opaque)
    {
        return true;
    }
    let mut words = line.split_whitespace().peekable();
    while let Some(word) = words.next() {
        if reference(
            word.trim_end_matches('.')
                .trim_matches(['(', ')', '[', ']', '"', '\'', ',', ';']),
        ) {
            return true;
        }
        if let Some(option) = word.strip_prefix("--")
            && !option.contains('=')
            && mentions(&option.to_ascii_lowercase())
            && words.peek().is_some_and(|value| literal(value))
        {
            return true;
        }
        if (word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("basic"))
            && let Some(value) = words
                .peek()
                .map(|s| s.trim_end_matches(['.', ',', ';', ')']))
            && literal(value)
            && value.len() >= 6
            && (value.len() >= 16
                || value.bytes().any(|b| {
                    b.is_ascii_uppercase() || b.is_ascii_digit() || b"+/=._-".contains(&b)
                }))
        {
            return true;
        }
    }
    PREFIXES.split_ascii_whitespace().any(|prefix| {
        lower.match_indices(prefix).any(|(i, _)| {
            if line[..i].ends_with(|c: char| c.is_ascii_alphanumeric()) {
                return false;
            }
            let tail = &line[i + prefix.len()..];
            let tail = &tail[..tail.floor_char_boundary(32)];
            let value = tail
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                .next()
                .unwrap_or("");
            value.len() >= 8
                && (value
                    .bytes()
                    .any(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
                    || value.len() >= 20)
        })
    })
}

pub(super) fn inspect(path: &str, text: &str) -> Result<(), String> {
    match text.lines().position(doubtful_line) {
        Some(i) => Err(format!(
            "{path}, line {} has doubtful text or unsupported rules",
            i + 1
        )),
        None => Ok(()),
    }
}

pub(super) fn show(out: &mut String, text: &str) {
    let lines = text
        .lines()
        .enumerate()
        .filter(|(_, line)| mentions(&line.to_ascii_lowercase()))
        .map(|(i, _)| (i + 1).to_string())
        .collect::<Vec<_>>();
    if !lines.is_empty() {
        let label = if lines.len() == 1 { "line" } else { "lines" };
        let _ = writeln!(out, "Check {label} {} for secrets.", lines.join(", "));
    }
    let _ = writeln!(out, "{text}");
}
