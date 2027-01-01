const MOMENTS = words("date time datetime-local month week");
const DAY = 86400000;
const NUMBER = /^-?(\d+|\d*\.\d+)([eE][-+]?\d+)?$/;
const WEEK_ONE = -3 * DAY;
const NAMED = globalThis.__liquid_colour;

function week(text) {
  const [, year, at] = /^(\d{4,6})-W(\d\d)$/.exec(text) ?? [];
  const first = Date.UTC(year, 0, 4);
  const monday = first - (new Date(first).getUTCDay() + 6) % 7 * DAY;
  const last = Date.UTC(Number(year) + 1, 0, 4);
  const weeks = Math.round((last - (new Date(last).getUTCDay() + 6) % 7 * DAY - monday) / (7 * DAY));
  return at >= 1 && at <= weeks ? monday + (at - 1) * 7 * DAY : NaN;
}

function clock(text) {
  const [, hour, minute, second = "0", part = "0"] = /^(\d\d):(\d\d)(?::(\d\d)(?:\.(\d{1,3}))?)?$/.exec(text) ?? [];
  return hour < 24 && minute < 60 && second < 60 ? ((hour * 60 + Number(minute)) * 60 + Number(second)) * 1000 + Number(part.padEnd(3, "0")) : NaN;
}

function day(text) {
  const [, year, month, date] = /^(\d{4,6})-(\d\d)-(\d\d)$/.exec(text) ?? [];
  const at = Date.UTC(year, month - 1, date);
  return year > 0 && new Date(at).getUTCMonth() === month - 1 && date > 0 ? at : NaN;
}

function amount(type, text) {
  switch (type) {
    case "number": case "range": return NUMBER.test(text) ? Number(text) : NaN;
    case "date": return day(text);
    case "time": return clock(text);
    case "month": {
      const [, year, month] = /^(\d{4,6})-(\d\d)$/.exec(text) ?? [];
      return year > 0 && month > 0 && month < 13 ? (year - 1970) * 12 + Number(month) - 1 : NaN;
    }
    case "week": return week(text);
    case "datetime-local": {
      const [date, time] = text.split(/[T ]/);
      return day(date) + clock(time ?? "");
    }
    default: return NaN;
  }
}

const two = (value) => `${value}`.padStart(2, "0");
const plain = (value) => `${Number(value.toPrecision(15))}`;

function written(type, value, size = 60000) {
  const at = new Date(value);
  const date = () => `${`${at.getUTCFullYear()}`.padStart(4, "0")}-${two(at.getUTCMonth() + 1)}-${two(at.getUTCDate())}`;
  const time = () => {
    const [second, part] = [at.getUTCSeconds(), at.getUTCMilliseconds()];
    const rest = part || size % 1000 ? `:${two(second)}.${`${part}`.padStart(3, "0")}` : second || size % 60000 ? `:${two(second)}` : "";
    return `${two(at.getUTCHours())}:${two(at.getUTCMinutes())}${rest}`;
  };
  switch (type) {
    case "date": return date();
    case "time": return time();
    case "month": return `${`${1970 + Math.floor(value / 12)}`.padStart(4, "0")}-${two((value % 12 + 12) % 12 + 1)}`;
    case "week": {
      const thursday = new Date(value + 3 * DAY);
      const year = thursday.getUTCFullYear();
      return `${year}-W${two(1 + Math.round((value - week(`${year}-W01`)) / (7 * DAY)))}`;
    }
    case "datetime-local": return `${date()}T${time()}`;
    default: return plain(value);
  }
}

const UNITS = { date: DAY, time: 1000, "datetime-local": 1000, week: 7 * DAY };

function steps({ type, min, max, step, value, defaultValue }) {
  const given = (text) => text === undefined || text === null ? NaN : amount(type, `${text}`);
  const unit = UNITS[type] ?? 1;
  const own = Number(step) > 0 ? Number(step) * unit : NaN;
  const usual = type === "time" || type === "datetime-local" ? 60000 : unit;
  const ranged = type === "range";
  const least = Number.isNaN(given(min)) ? ranged ? 0 : NaN : given(min);
  const most = Number.isNaN(given(max)) ? ranged ? 100 : NaN : given(max);
  const starts = [given(min), given(defaultValue ?? value), type === "week" ? WEEK_ONE : 0];
  return {
    least, most: ranged ? Math.max(most, least) : most,
    size: step === "any" ? null : Number.isNaN(own) ? usual : own,
    base: starts.find((start) => !Number.isNaN(start)),
  };
}

const within = (value, { least, most }) => Math.max(Number.isNaN(least) ? value : least, Math.min(value, Number.isNaN(most) ? value : most));
const fits = (value, { size, base }) => {
  if (size === null) return true;
  const count = (value - base) / size;
  return Math.abs(count - Math.round(count)) < 1e-9 * Math.max(1, Math.abs(count));
};

function ranged(props, text) {
  const rules = steps(props);
  const given = amount("range", text);
  let value = within(Number.isNaN(given) ? rules.least + (rules.most - rules.least) / 2 : given, rules);
  if (!fits(value, rules)) {
    value = rules.base + Math.round((value - rules.base) / rules.size) * rules.size;
    if (value > rules.most) value -= rules.size;
    if (value < rules.least) value += rules.size;
  }
  return plain(value);
}

function clean(type, props, text) {
  if (type === "textarea") return text.replace(/\r\n?/g, "\n");
  switch (type) {
    case "number": return NUMBER.test(text) && Number.isFinite(Number(text)) ? text : "";
    case "range": return ranged(props, text);
    case "color": return NAMED(text) ?? "#000000";
    case "email": case "url": {
      const line = text.replace(/[\r\n]/g, "");
      return props.multiple ? line.split(",").map((part) => part.trim()).join(",") : line.trim();
    }
    case "datetime-local": return Number.isNaN(amount(type, text)) ? "" : text.replace(" ", "T");
    default:
      if (MOMENTS.has(type)) return Number.isNaN(amount(type, text)) ? "" : text;
      return text.replace(/[\r\n]/g, "");
  }
}

const MONTHS = "January February March April May June July August September October November December".split(" ");

function spoken(type, value) {
  if (type === "number" || type === "range") return plain(value);
  const text = written(type, value);
  const date = (text) => text.replace(/^(\d+)-(\d+)-(\d+)$/, "$2/$3/$1");
  const time = (text) => {
    const [hour, ...rest] = text.split(":");
    return `${hour % 12 || 12}:${rest.join(":")} ${hour < 12 ? "AM" : "PM"}`;
  };
  switch (type) {
    case "date": return date(text);
    case "time": return time(text);
    case "month": return `${MONTHS[text.slice(-2) - 1]} ${text.slice(0, -3)}`;
    case "week": return `Week ${text.slice(-2)}, ${text.slice(0, -4)}`;
    default: return `${date(text.split("T")[0])}, ${time(text.split("T")[1])}`;
  }
}

function mistyped(type, value) {
  if (type === "url") return /^((https?|ftp|wss?):[/\\]*([^/\\?#@]*@)?[^/\\?#:@]+(:\d*)?([/\\?#]|$)|(?!(https?|ftp|wss?):)[a-z][a-z0-9+.-]*:)/i.test(value) ? "" : "Please enter a URL.";
  if (!value.includes("@")) return `Please include an '@' in the email address. '${value}' is missing an '@'.`;
  const [name, place, ...more] = value.split("@");
  if (name === "") return `Please enter a part followed by '@'. '${value}' is incomplete.`;
  if (place === "" && more.length === 0) return `Please enter a part following '@'. '${value}' is incomplete.`;
  if (more.length > 0) return "A part following '@' should not contain the symbol '@'.";
  const sign = /[^a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]/.exec(name);
  if (sign) return `A part followed by '@' should not contain the symbol '${sign[0]}'.`;
  if (/^\.|\.$|\.\./.test(place)) return `'.' is used at a wrong position in '${place}'.`;
  const odd = /[^a-zA-Z0-9.-]/.exec(place);
  if (odd) return `A part following '@' should not contain the symbol '${odd[0]}'.`;
  return /(^|\.)-|-(\.|$)/.test(place) ? "Please enter an email address." : "";
}

function outside(type, value, rules) {
  const timed = MOMENTS.has(type);
  const also = fits(value, rules) ? undefined : "stepMismatch";
  if (value < rules.least) return ["rangeUnderflow", `Value must be ${timed ? `${spoken(type, rules.least)} or later` : `greater than or equal to ${spoken(type, rules.least)}`}.`, also];
  if (value > rules.most) return ["rangeOverflow", `Value must be ${timed ? `${spoken(type, rules.most)} or earlier` : `less than or equal to ${spoken(type, rules.most)}`}.`, also];
  if (!also) return null;
  const low = rules.base + Math.floor((value - rules.base) / rules.size) * rules.size;
  const near = [low, low + rules.size].filter((step) => !(step < rules.least) && !(step > rules.most)).map((step) => spoken(type, step));
  return ["stepMismatch", near.length === 2
    ? `Please enter a valid value. The two nearest valid values are ${near[0]} and ${near[1]}.`
    : `Please enter a valid value. The nearest valid value is ${near[0]}.`];
}

function stepped(props, text, count, free = null) {
  const rules = steps(props);
  const { least, most, base } = rules;
  const size = rules.size ?? free;
  if (size === null) throw new Error('stepUp() and stepDown() need a step other than "any"');
  const held = amount(props.type, text);
  const local = new Date();
  const today = Date.UTC(local.getFullYear(), local.getMonth(), local.getDate());
  const day = props.type === "time" ? { least: Math.max(least || 0, 0), most: Math.min(Number.isNaN(most) ? DAY : most, DAY - 1) } : rules;
  let value = !Number.isNaN(held) ? held : props.type === "date" || props.type === "week" ? base + Math.floor((today - base) / size) * size : 0;
  const rest = fits(value, rules) ? count : count - Math.sign(count);
  if (rest !== count) value = base + (count < 0 ? Math.floor : Math.ceil)((value - base) / size) * size;
  value += size * rest;
  if (value < day.least) value = base + Math.ceil((day.least - base) / size - 1e-9) * size;
  if (value > day.most) value = base + Math.floor((day.most - base) / size + 1e-9) * size;
  if (value < day.least || rest > 0 && value < held || rest < 0 && value > held) return text;
  return written(props.type, value, size);
}
