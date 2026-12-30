const INSTEAD = {
  language: `Apps know the languages ${Object.keys(LANGUAGES).join(", ")}`,
  DisplayNames: "write the names out", ListFormat: 'use join(", ")',
  PluralRules: "compare the number yourself", RelativeTimeFormat: "write the words out", Segmenter: "use [...text]", DurationFormat: "write the words out",
};
const absent = (name, hint) => { throw new Error(`Apps have no ${name}; ${hint}`); };
const languages = new Map();
for (const tag of ["en-US", "de-DE", "fr-FR", "es-ES", "it-IT", "nl-NL", "pt-BR", "zh-CN", ...Object.keys(LANGUAGES)]) {
  for (const name of [tag, tag.slice(0, 2)]) if (!languages.has(name.toLowerCase()) || name === tag) languages.set(name.toLowerCase(), tag);
}
const opened = new Map();
const ZEROS = { latn: "0", deva: "०", beng: "০", guru: "੦", gujr: "૦", orya: "୦", tamldec: "௦", telu: "౦", knda: "೦", mlym: "൦", thai: "๐", laoo: "໐", tibt: "༠", mymr: "၀", khmr: "០" };
const OWN_DIGITS = ["ar-EG", "ko-KR", "nb-NO", "vi-VN"];

function digitsAsked(tag) {
  const [start, system] = String(tag).toLowerCase().split("-u-nu-");
  const known = languages.get(start);
  return known && ZEROS[system] && !OWN_DIGITS.includes(known) ? `${known} ${ZEROS[system]}` : undefined;
}

function languageOf(asked) {
  const tags = asked === undefined ? ["en-US"] : typeof asked === "string" ? [asked] : [...asked];
  const tag = tags.length === 0 ? "en-US" : tags.map((one) => languages.get(String(one).toLowerCase()) ?? digitsAsked(one)).find(Boolean);
  const plain = tags.map((one) => String(one).split("-u-")).find(([start, rest]) => rest && languages.has(start.toLowerCase()))?.[0];
  if (!tag) absent(`language "${tags.join(", ")}"`, plain ? `write "${plain}"; Apps know one calendar for each language and not these digits` : INSTEAD.language);
  if (!opened.has(tag)) {
    const [known, zero] = tag.split(" ");
    const own = Object.fromEntries(Object.entries({ ...LANGUAGES["en-US"], ...LANGUAGES[known] }).map(([name, text]) => [name, text.split("|")]));
    const symbols = (list) => new Map(list.filter(Boolean).map((one) => [one.slice(0, 3), one.slice(3)]));
    const names = (list) => list.map((one) => one.split(","));
    if (zero) own.digits = [Array.from({ length: 10 }, (_, digit) => String.fromCodePoint(zero.codePointAt(0) + digit)).join("")];
    opened.set(tag, Object.assign(unpacked(own), { tag, symbols: symbols(own.symbols), narrow: new Map([...symbols(NARROW.split("|")), ...symbols(own.narrow)]), months: names(own.months), weekdays: names(own.weekdays) }));
  }
  return opened.get(tag);
}

function choose(options, name, values, usual) {
  const value = options[name];
  if (value === undefined) return usual;
  if (!values.includes(value)) absent(`${name}: ${JSON.stringify(value)} in number and date formats`, `use ${values.map((one) => JSON.stringify(one)).join(", ")}`);
  return value;
}

function count(options, name, least, most) {
  if (options[name] === undefined) return undefined;
  const value = Number(options[name]);
  if (!(value >= least && value <= most)) throw new RangeError(`${name} value is out of range.`);
  return Math.floor(value);
}

function digitsOf(options, compact, least, most) {
  const significant = [count(options, "minimumSignificantDigits", 1, 21), count(options, "maximumSignificantDigits", 1, 21)];
  const [low, high] = [count(options, "minimumFractionDigits", 0, 100), count(options, "maximumFractionDigits", 0, 100)];
  if (significant.some((one) => one !== undefined)) {
    const [from = 1, to = 21] = significant;
    if (from > to) throw new RangeError("maximumSignificantDigits value is out of range.");
    return { significant: [from, to] };
  }
  if (low === undefined && high === undefined) return compact ? { compact: true } : { fraction: [least, most] };
  if (low > high) throw new RangeError("maximumFractionDigits value is out of range.");
  return { fraction: [low ?? Math.min(least, high), high ?? Math.max(most, low)] };
}

const NUMBER_STYLES = ["decimal", "percent", "currency"];
const CUTS = CURRENCY_DIGITS.split("|");

function numberRules(options) {
  const rules = {
    style: choose(options, "style", NUMBER_STYLES, "decimal"),
    shown: choose(options, "currencyDisplay", ["symbol", "narrowSymbol", "code"], "symbol"),
    compact: choose(options, "notation", ["standard", "compact"], "standard") === "compact",
    sign: choose(options, "signDisplay", ["auto", "always", "never", "exceptZero", "negative"], "auto"),
    whole: count(options, "minimumIntegerDigits", 1, 21) ?? 1,
  };
  choose(options, "compactDisplay", ["short"]);
  choose(options, "currencySign", ["standard"]);
  choose(options, "roundingMode", ["halfExpand"]);
  choose(options, "roundingPriority", ["auto"]);
  choose(options, "roundingIncrement", [1]);
  choose(options, "trailingZeroDisplay", ["auto"]);
  choose(options, "numberingSystem", ["latn"]);
  rules.grouped = { true: "always", false: false }[choose(options, "useGrouping", [true, false, "auto", "always", "min2"], rules.compact ? "min2" : "auto")] ?? (options.useGrouping || (rules.compact ? "min2" : "auto"));
  if (rules.style !== "currency") return Object.assign(rules, digitsOf(options, rules.compact, 0, rules.style === "percent" ? 0 : 3));
  if (options.currency === undefined) throw new TypeError("Currency code is required with currency style.");
  rules.currency = String(options.currency).toUpperCase();
  if (!/^[A-Z]{3}$/.test(rules.currency)) throw new RangeError(`Invalid currency code : ${options.currency}`);
  const cut = rules.compact ? 0 : Number(CUTS.find((one) => one.startsWith(rules.currency))?.slice(3) ?? 2);
  return Object.assign(rules, digitsOf(options, rules.compact, cut, rules.compact ? 3 : cut));
}

function decimalOf(value) {
  const [, whole, part = "", power = 0] = String(value).match(/^-?(\d+)\.?(\d*)(?:e([+-]\d+))?$/);
  const all = whole + part;
  const digits = all.replace(/^0+/, "");
  return { digits, point: digits === "" ? 0 : whole.length + Number(power) - (all.length - digits.length) };
}

function cutAt({ digits, point }, end) {
  if (end >= digits.length) return { digits, point };
  if (end < 0) return { digits: "", point: 0 };
  const kept = digits.slice(0, end);
  if (digits[end] < "5") return { digits: kept, point: kept === "" ? 0 : point };
  const raised = (BigInt(kept || "0") + 1n).toString();
  return raised.length > kept.length ? { digits: raised, point: point + 1 } : { digits: raised, point };
}

function rounded(number, rules) {
  const limits = rules.significant ?? rules.fraction;
  if (rules.compact && !limits) return { ...cutAt(number, Math.max(number.point, 2)), least: 0 };
  if (rules.fraction) return { ...cutAt(number, number.point + limits[1]), least: limits[0] };
  const cut = cutAt(number, limits[1]);
  return { ...cut, least: Math.max(0, limits[0] - (cut.digits === "" ? 1 : cut.point)) };
}

function scaled(number, rules, own) {
  const step = (power) => own.compact[Math.min(power - 3, own.compact.length - 1)]?.match(/^(\d+)([^]*)$/) ?? [null, "0", ""];
  const cut = (power) => {
    const [, shift, unit] = step(power);
    return { ...rounded({ digits: number.digits, point: number.digits === "" ? 0 : number.point - shift }, rules), unit, shift: Number(shift) };
  };
  if (!rules.compact) return { ...rounded(number, rules), unit: "" };
  const first = cut(number.point - 1);
  const power = first.digits === "" ? number.point - 1 : first.point + first.shift - 1;
  return step(power)[2] === first.unit ? first : cut(power);
}

const localDigits = (own, text) => (own.digits[0] ? text.replace(/\d/g, (digit) => own.digits[0][digit]) : text);

function spaced(whole, rules, wide, least, sign) {
  const from = { always: 1, min2: 2, auto: Number(least) }[rules.grouped];
  if (!from || whole.length < 3 + from) return whole;
  return whole.replace(wide === "2" ? /\B(?=(\d{2})*\d{3}$)/g : /\B(?=(\d{3})+$)/g, sign);
}

function writtenNumber(own, rules, value) {
  const big = typeof value === "bigint";
  const amount = big ? value : Number(value);
  const [decimal, ...group] = rules.style === "currency" ? own.money[0] : own.number[0];
  let [shown, zero, unit] = [own.nan[0], false, ""];
  if (big || Number.isFinite(amount)) {
    const exact = decimalOf(amount);
    if (rules.style === "percent" && exact.digits !== "") exact.point += 2;
    const cut = scaled(exact, rules, own);
    const digits = "0".repeat(Math.max(0, -cut.point)) + cut.digits.padEnd(cut.point, "0");
    const whole = digits.slice(0, Math.max(0, cut.point)).padStart(rules.whole, "0");
    const part = digits.slice(Math.max(0, cut.point)).replace(/0+$/, "").padEnd(cut.least, "0");
    [zero, unit] = [cut.digits === "", cut.unit];
    const few = part.replace(/0+$/, "") === "" && Number(whole) % 100 > 2 && Number(whole) % 100 < 11;
    shown = spaced(whole, rules, own.groups[unit && rules.style === "percent" ? 0 : NUMBER_STYLES.indexOf(rules.style)], own.least[0], group.join("")) + (part && decimal + part) + unit.split("~").at(few ? -1 : 0);
  } else if (!Number.isNaN(amount)) shown = "∞";
  else zero = true;
  const minus = big ? amount < 0n : amount < 0 || Object.is(amount, -0);
  const sign = { auto: minus && "-", always: minus ? "-" : "+", never: false, exceptZero: !zero && (minus ? "-" : "+"), negative: minus && !zero && "-" }[rules.sign];
  return localDigits(own, dressed(own, rules, shown, sign));
}

function dressed(own, rules, shown, sign) {
  const mark = sign ? own.signs[Number(sign === "+")] : "";
  const shape = (list, from) => list[from + (sign ? 1 : 0)].replace("-", () => mark);
  const shortened = rules.compact && /^\d.*\p{L}/u.test(shown);
  const ended = shortened ? shown + own.decimal[2].split("#")[1] : shown;
  if (rules.style === "decimal") return shape(own.decimal, 0).replace("#", () => ended);
  if (rules.style === "percent") return shape(own.percent, rules.compact ? 2 : 0).replace("#", () => ended);
  const symbol = (rules.shown === "narrowSymbol" && own.narrow.get(rules.currency)) || (rules.shown !== "code" && own.symbols.get(rules.currency)) || rules.currency;
  const from = shortened ? 4 : 0;
  const pattern = shape(own.currency, from);
  const beside = pattern.indexOf("¤") < pattern.indexOf("#") ? symbol.at(-1) : symbol[0];
  return (/\p{S}/u.test(beside) || !/\d/.test(shown) ? pattern : shape(own.currency, from + 2)).replace(/[#¤]/g, (one) => (one === "#" ? shown : symbol));
}

const STYLES = [undefined, "full", "long", "medium", "short"], WIDTHS = [undefined, "short", "long", "narrow"], FIGURES = [undefined, "numeric", "2-digit"];
const MONTH_WIDTHS = [undefined, "numeric", "2-digit", "short", "long", "narrow"];
const DATE_PARTS = { weekday: WIDTHS, year: FIGURES, month: MONTH_WIDTHS, day: FIGURES }, TIME_PARTS = { hour: FIGURES, minute: FIGURES, second: FIGURES };

function cycleOf(options) {
  if (options.hour12 !== undefined) return options.hour12 ? 1 : 2;
  const cycle = choose(options, "hourCycle", ["h12", "h23"]);
  return cycle ? (cycle === "h12" ? 1 : 2) : 0;
}

function dateRules(options, usual) {
  for (const name of ["era", "dayPeriod", "fractionalSecondDigits", "timeZoneName"]) if (options[name] !== undefined) absent(`${name} in dates`, "write it beside the date");
  choose(options, "calendar", ["gregory"]);
  choose(options, "numberingSystem", ["latn"]);
  choose(options, "formatMatcher", ["best fit", "basic"]);
  const rules = { zone: choose(options, "timeZone", ["UTC"]), cycle: cycleOf(options), twelve: options.hour12 === undefined && options.hourCycle === "h12" };
  const styles = { date: choose(options, "dateStyle", STYLES), time: choose(options, "timeStyle", [undefined, "medium", "short"]) };
  const place = (parts) => Object.entries(parts).reduce((all, [name, values]) => all * values.length + values.indexOf(choose(options, name, values)), 0);
  const [date, time] = [place(DATE_PARTS), place(TIME_PARTS)];
  if (styles.date || styles.time) {
    if (date || time) throw new TypeError("dateStyle and timeStyle stand alone, without weekday, day, month, year, hour, minute or second");
    if ((usual === "date" && styles.time) || (usual === "time" && styles.date)) throw new TypeError(`Invalid option : ${styles.time && usual === "date" ? "timeStyle" : "dateStyle"}`);
    return { ...rules, styles };
  }
  const plain = usual === "time" ? !time : usual === "date" ? !date : !date && !time;
  return { ...rules, date: plain && usual !== "time" ? 22 : date, time: plain && (usual === "time" || usual === "all") ? 13 : time };
}

function periodAt(own, hour) {
  const name = own.periods[hour];
  return name === "~" ? periodAt(own, hour - 1) : name;
}

function writtenDate(own, rules, value) {
  const at = value === undefined ? new Date() : new Date(value);
  if (Number.isNaN(at.getTime())) throw new RangeError("Invalid time value");
  const read = (name) => at[`get${rules.zone ?? ""}${name}`]();
  if (own.epoch[0] !== "0" && at.getTime() < -12219292800000) absent("dates before 1582 in this language", "write them out");
  const { date, time, cycle, styles } = rules;
  const weekday = date % 54 === 0 && date > 0 && time > 0;
  const pattern = styles
    ? own.styles[(cycle * 5 + STYLES.indexOf(styles.date)) * 3 + [undefined, "medium", "short"].indexOf(styles.time)]
    : weekday ? own.odd[((date / 54 - 1) * 3 + cycle) * 27 + time] : date && time ? filled(own.joins[date], own.dates[date], own.times[cycle * 27 + time]) : own.dates[date] || own.times[cycle * 27 + time];
  const two = (number) => String(number).padStart(2, "0");
  const [hour, year] = [read("Hours"), read("FullYear") + Number(own.epoch[0])];
  const half = own.half[hour < 12 ? 0 : 1];
  const shown = {
    d: read("Date"), m: read("Month") + 1, k: hour, q: hour || 24, h: hour % 12 || 12, j: hour % 12 || (rules.twelve ? 12 : 0), i: read("Minutes"), s: read("Seconds"),
    a: half, b: periodAt(own, hour) || half, y: year > 0 ? year : 1 - year, n: own.months, w: own.weekdays,
  };
  const names = { n: read("Month"), w: read("Day") };
  return localDigits(own, pattern.replace(/'([^']*)'|([a-zA-Z])(\d?)/g, (_, text, token, list) => {
    if (text !== undefined) return text;
    if (list !== "") return shown[token][list][names[token]];
    return token in shown ? shown[token] : two(shown[token.toLowerCase()] % 100);
  }));
}

const asOptions = (options) => (options === undefined ? {} : Object(options));
const parted = ["formatToParts", "formatRange", "formatRangeToParts", "resolvedOptions"];
const formats = (name, rulesOf, write) => {
  function Format(language, options) {
    const [own, rules] = [languageOf(language), rulesOf(asOptions(options))];
    const format = Object.assign(Object.create(Format.prototype), { format: (value) => write(own, rules, value) });
    return format;
  }
  for (const method of parted) Format.prototype[method] = () => absent(`${name}.${method}`, "use format");
  Format.supportedLocalesOf = (asked) => (typeof asked === "string" ? [asked] : [...asked]).filter((tag) => languages.has(String(tag).toLowerCase()));
  return Format;
};
const dateWriter = (usual) => function (language, options) {
  const [own, rules] = [languageOf(language), dateRules(asOptions(options), usual)];
  return Number.isNaN(this.getTime()) ? "Invalid Date" : writtenDate(own, rules, this);
};
const numberWriter = function (language, options) {
  return writtenNumber(languageOf(language), numberRules(asOptions(options)), this.valueOf());
};
const method = (prototype, name, value) => Object.defineProperty(prototype, name, { value, writable: true, configurable: true });

for (const [name, usual] of [["toLocaleString", "all"], ["toLocaleDateString", "date"], ["toLocaleTimeString", "time"]]) method(Date.prototype, name, dateWriter(usual));
for (const { prototype } of [Number, BigInt]) method(prototype, "toLocaleString", numberWriter);
method(globalThis, "Intl", {
  NumberFormat: formats("Intl.NumberFormat", numberRules, writtenNumber),
  DateTimeFormat: formats("Intl.DateTimeFormat", (options) => dateRules(options, "any"), writtenDate),
});
for (const name of ["DisplayNames", "ListFormat", "PluralRules", "RelativeTimeFormat", "Segmenter", "DurationFormat"])
  method(globalThis.Intl, name, function () { absent(`Intl.${name}`, INSTEAD[name]); });
