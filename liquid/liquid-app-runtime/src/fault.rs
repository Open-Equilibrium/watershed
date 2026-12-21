use crate::{
    AppError, CPU_TIME_LIMIT_MS, MEMORY_LIMIT_BYTES, STACK_LIMIT_BYTES,
    error::{limit, run},
    transform::Modules,
};
use rquickjs::{Ctx, Error as JsError, FromJs, Value, convert::Coerced};
use rustix::time::{ClockId, clock_gettime};
use std::{
    cell::{Cell, RefCell},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

const ABSENT: &[(&str, &str)] = &[
    (
        "document",
        "Apps have no document; use state, className and ref",
    ),
    (
        "window",
        "Apps have no window; setTimeout and the other names work without it",
    ),
    (
        "requestAnimationFrame",
        "use <canvas animate draw> or @keyframes",
    ),
    (
        "fetch",
        "Apps have no internet access; read data with useQuery",
    ),
    (
        "XMLHttpRequest",
        "Apps have no internet access; read data with useQuery",
    ),
    (
        "WebSocket",
        "Apps have no internet access; read data with useQuery",
    ),
    ("localStorage", "keep data in a table of the App"),
    ("sessionStorage", "keep data with useState"),
    (
        "matchMedia",
        "use @media in a stylesheet, or dark and reduced in <canvas draw>",
    ),
    (
        "getComputedStyle",
        "use style.getPropertyValue in <canvas draw>",
    ),
    ("FormData", "keep the values of the fields in state"),
    ("MutationObserver", "use useEffect"),
    (
        "Image",
        "import the file and use <img> or drawImage in <canvas draw>",
    ),
    ("Audio", "sound is not supported yet"),
    ("alert", "show the message as an element"),
    ("confirm", "show the question as an element"),
    ("prompt", "show an <input>"),
];

#[derive(Clone)]
pub struct Faults {
    modules: Rc<Modules>,
    deadline: Rc<Cell<u64>>,
    rejected: Rc<RefCell<Vec<(u64, AppError)>>>,
    places_limits: bool,
}

impl Faults {
    pub fn new(modules: Rc<Modules>, places_limits: bool) -> Self {
        Self {
            modules,
            deadline: Rc::new(Cell::new(cpu_deadline())),
            rejected: Rc::default(),
            places_limits,
        }
    }

    pub fn renew(&self) {
        self.deadline.set(cpu_deadline());
    }

    pub fn expired(&self) -> bool {
        thread_cpu_nanos() > self.deadline.get()
    }

    pub fn track<'js>(
        &self,
        ctx: &Ctx<'js>,
        promise: &Value<'js>,
        reason: &Value<'js>,
        handled: bool,
    ) {
        let mut hasher = DefaultHasher::new();
        promise.hash(&mut hasher);
        let promise = hasher.finish();
        let mut rejected = self.rejected.borrow_mut();
        match handled {
            true => rejected.retain(|(held, _)| *held != promise),
            false => rejected.push((promise, self.describe(ctx, reason))),
        }
    }

    pub fn rejection(&self) -> Option<AppError> {
        self.rejected
            .borrow_mut()
            .drain(..)
            .next()
            .map(|(_, error)| error)
    }

    pub fn classify(&self, ctx: &Ctx<'_>, error: JsError) -> AppError {
        match error {
            JsError::Exception => self.describe(ctx, &ctx.catch()),
            JsError::Allocation => exceeded("", "memory", MEMORY_LIMIT_BYTES, "bytes"),
            _ if self.expired() => exceeded("", "CPU time", CPU_TIME_LIMIT_MS as usize, "ms"),
            error => run(error.to_string()),
        }
    }

    fn describe<'js>(&self, ctx: &Ctx<'js>, thrown: &Value<'js>) -> AppError {
        let field = |key: &str| {
            let value = match thrown.as_object() {
                Some(object) => object.get::<_, Option<Coerced<String>>>(key).ok()?,
                None if key == "message" => Coerced::<String>::from_js(ctx, thrown.clone()).ok(),
                None => None,
            };
            value.map(|text| text.0)
        };
        let message = field("message").unwrap_or_default();
        let refused = thrown.as_object().and_then(|held| held.get("refused").ok());
        if refused == Some(true) {
            return run(message);
        }
        let place = field("stack")
            .and_then(|stack| locate(&stack, &self.modules))
            .unwrap_or_default();
        let limited = if self.places_limits { &place } else { "" };
        if self.expired() {
            return exceeded(limited, "CPU time", CPU_TIME_LIMIT_MS as usize, "ms");
        }
        if message.contains("out of memory") {
            return exceeded(limited, "memory", MEMORY_LIMIT_BYTES, "bytes");
        }
        if message.contains("Maximum call stack size exceeded") {
            return exceeded(limited, "stack", STACK_LIMIT_BYTES, "bytes");
        }
        let missing = message.strip_suffix(" is not defined");
        let hint = ABSENT.iter().find(|(name, _)| Some(*name) == missing);
        let hint = hint.map_or_else(String::new, |(_, hint)| format!("; {hint}"));
        match field("name").filter(|name| !name.is_empty()) {
            Some(name) => run(format!("{place}{name}: {message}{hint}")),
            None => run(format!("{place}{message}{hint}")),
        }
    }
}

fn exceeded(place: &str, what: &str, most: usize, unit: &str) -> AppError {
    limit(format!(
        "{place}App exceeded its {what} limit of {most} {unit}"
    ))
}

fn thread_cpu_nanos() -> u64 {
    let time = clock_gettime(ClockId::ThreadCPUTime);
    (time.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(time.tv_nsec as u64)
}

fn cpu_deadline() -> u64 {
    thread_cpu_nanos().saturating_add(CPU_TIME_LIMIT_MS * 1_000_000)
}

fn locate(stack: &str, modules: &Modules) -> Option<String> {
    stack.lines().find_map(|frame| {
        let mut parts = frame.trim_end_matches(')').rsplitn(3, ':');
        let column: u32 = parts.next()?.parse().ok()?;
        let line: u32 = parts.next()?.parse().ok()?;
        let at = parts.next()?;
        let (name, built) = modules
            .iter()
            .filter(|(name, _)| {
                at.strip_suffix(name.as_str())
                    .is_some_and(|before| before.ends_with(['(', ' ']))
            })
            .max_by_key(|(name, _)| name.len())?;
        let map = oxc_sourcemap::SourceMap::from_json_string(&built.map).ok()?;
        let (line, column) = (line.checked_sub(1)?, column.checked_sub(1)?);
        let token = map
            .lookup_token(&map.generate_lookup_table(), line, column)
            .or_else(|| map.get_tokens().find(|token| token.get_dst_line() == line))?;
        Some(format!(
            "{name}:{}:{}: ",
            token.get_src_line() + 1,
            token.get_src_col() + 1
        ))
    })
}

#[cfg(test)]
impl Faults {
    pub fn expire(&self) {
        self.deadline.set(thread_cpu_nanos() - 1);
    }
}
