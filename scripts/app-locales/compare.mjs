export const SAMPLES = [
  '(1234567.891).toLocaleString()',
  '(1234).toLocaleString("en-US")',
  '(0.12345).toLocaleString("en-US", { maximumFractionDigits: 4 })',
  '(1.005).toLocaleString("en-US", { maximumFractionDigits: 2 })',
  'new Intl.NumberFormat("de-AT", { style: "currency", currency: "EUR" }).format(-1234.5)',
  'new Intl.NumberFormat("de-CH", { style: "currency", currency: "CHF" }).format(-1234.5)',
  'new Intl.NumberFormat("pl", { notation: "compact" }).format(999999)',
  'Intl.NumberFormat("es", { style: "percent", minimumFractionDigits: 1 }).format(0.4567)',
  '(12345678901234567890n).toLocaleString("fr")',
  'new Date(Date.UTC(2024, 1, 29, 13, 5, 9)).toLocaleString("en-US", { timeZone: "UTC" })',
  'new Date(Date.UTC(2024, 1, 29, 13, 5, 9)).toLocaleDateString("en-GB", { month: "long", year: "numeric", timeZone: "UTC" })',
  'new Date(Date.UTC(2024, 1, 29, 13, 5, 9)).toLocaleTimeString("de", { hour: "2-digit", minute: "2-digit", timeZone: "UTC" })',
  'new Intl.DateTimeFormat("pl", { dateStyle: "full", timeStyle: "short", timeZone: "UTC" }).format(0)',
  'new Date(NaN).toLocaleDateString()',
  'new Intl.NumberFormat("ar-EG", { style: "currency", currency: "EGP" }).format(-1234567.5)',
  'new Intl.NumberFormat("hi-IN", { notation: "compact" }).format(1234567)',
  '(1234567.891).toLocaleString("bn-BD")',
  '["hi-IN-u-nu-deva", "th-u-nu-thai", "bn-BD-u-nu-latn"].map(tag => (1234567.891).toLocaleString(tag)).join(" ")',
  ...["ja-JP", "ko-KR", "ru-RU", "th-TH", "tr-TR", "vi-VN", "zh-TW"].map(tag => `new Date(Date.UTC(2024, 1, 29, 21, 5, 9)).toLocaleString("${tag}", { dateStyle: "full", timeStyle: "short", timeZone: "UTC" })`),
  ...['"en"', '"de"', '"sv", { sensitivity: "base" }', '"tr"', '"cs"', '"hu"', '"ru"', '"en", { numeric: true }', '"en-u-kn", { caseFirst: "upper" }', '"en", { ignorePunctuation: true }'].map(how => `["Zoë","zoe","Äpfel","apfel","Öl","ol","Ağaç","ılık","ilk","csak","cukor","čaj","chata","Жук","ёж","file 10","file 9","File-9","straße","STRASSE","日本","가나","ก","เก","🍎","€5","5","(a)"].sort(new Intl.Collator(${how}).compare).join(" ")`),
  '["b", "a", "C", "ä"].sort((one, other) => one.localeCompare(other)).join("")',
  '"" + "résumé".localeCompare("Resume", "fr", { sensitivity: "base" }) + "a".localeCompare("b") + "b".localeCompare("a")',
];

export function compare({ code, tags, samples }) {
  const native = { ...Object.fromEntries(["NumberFormat", "DateTimeFormat", "supportedValuesOf"].map(name => [name, Intl[name]])) };
  const natives = [Date, Number, BigInt].map(type => [type, Object.getOwnPropertyDescriptors(type.prototype)]);
  const sampled = () => samples.map(sample => [sample, new Function(`return ${sample}`)()]);
  const [expected, own] = [sampled(), Intl];
  new Function(code)();
  const wrong = sampled().flatMap(([sample, shown], index) => (shown === expected[index][1] ? [] : [`${sample}: ${shown} not ${expected[index][1]}`]));
  let count = samples.length;
  function tally(kind, tag, options, values) {
    const [theirs, mine] = [new native[kind](tag, options), new Intl[kind](tag, options)];
    for (const value of values) {
      count++;
      const [want, have] = [theirs.format(value), mine.format(value)];
      if (want !== have) wrong.push(`${tag} ${JSON.stringify(options)} ${value}: ${JSON.stringify(have)} not ${JSON.stringify(want)}`);
    }
  }
  const NUMBERS = [0, -0, 1, -1, 0.5, 1.5, 2.5, -2.5, 0.05, 1.005, 0.000012345, 12, 99.995, 999, 999.5, 1000, 1234.5, 9999, 9999.5, 10000, 12345.678, 99950, 999499, 999500, 999999, 1e6, -1234567.891, 2e6, 1.05e9, 5e9, 12e10, 1e12, 123456789012345, 9.5e15, 1e21, 1.5e-7, NaN, Infinity, -Infinity, 12345678901234567890n, -5n];
  const SETS = [
    {}, { maximumFractionDigits: 0 }, { minimumFractionDigits: 2 }, { minimumFractionDigits: 1, maximumFractionDigits: 6 }, { maximumSignificantDigits: 3 }, { minimumSignificantDigits: 5 },
    { minimumSignificantDigits: 2, maximumSignificantDigits: 4 }, { useGrouping: false }, { useGrouping: "always" }, { useGrouping: "min2" }, { useGrouping: true }, { minimumIntegerDigits: 3 },
    ...["always", "never", "exceptZero", "negative"].map(signDisplay => ({ signDisplay })), { notation: "compact" }, { notation: "compact", maximumFractionDigits: 1 }, { notation: "compact", maximumSignificantDigits: 3 },
    { notation: "compact", minimumFractionDigits: 2 }, { notation: "compact", useGrouping: true },
  ];
  const currencies = native.supportedValuesOf("currency");
  const moments = [0, 1, 11, 12, 13, 23].map((hour, index) => Date.UTC(2020 + index, index * 2 + 1, 27 - index * 5, hour, index * 11, 59 - index * 9)).concat(-6e13, Date.UTC(1999, 11, 31, 23, 59));
  const all = lists => lists.reduce((sets, [name, values]) => sets.flatMap(set => values.map(value => (value === undefined ? set : { ...set, [name]: value }))), [{}]);
  const FIGURES = [undefined, "numeric", "2-digit"], WORDS = [undefined, "short", "long", "narrow"], CYCLES = [{}, { hour12: true }, { hour12: false }, { hourCycle: "h12" }, { hourCycle: "h23" }];
  const DAYS = all([["weekday", WORDS], ["year", FIGURES], ["month", [...FIGURES, "short", "long", "narrow"]], ["day", FIGURES]]);
  const HOURS = all([["hour", FIGURES], ["minute", FIGURES], ["second", FIGURES]]);
  const STYLES = all([["dateStyle", ["full", "long", "medium", "short", undefined]], ["timeStyle", ["medium", "short", undefined]]]);
  for (const tag of tags) {
    const dates = tag.startsWith("th") ? moments.filter(date => date > -12219292800000) : moments;
    for (const set of SETS) for (const style of [{}, { style: "percent" }, { style: "currency", currency: "EUR" }, { style: "currency", currency: "CHF" }, { style: "currency", currency: "JPY" }]) tally("NumberFormat", tag, { ...set, ...style }, NUMBERS);
    for (const currency of currencies) for (const currencyDisplay of ["symbol", "narrowSymbol", "code"]) tally("NumberFormat", tag, { style: "currency", currency, currencyDisplay }, [1234.5, -1]);
    for (const cycle of CYCLES) for (const set of [...DAYS, ...HOURS, ...STYLES]) tally("DateTimeFormat", tag, { ...set, ...cycle, timeZone: "UTC" }, dates);
    for (const day of DAYS) for (const hour of HOURS) for (const cycle of [{}, { hour12: true }, { hour12: false }]) tally("DateTimeFormat", tag, { ...day, ...hour, ...cycle, timeZone: "UTC" }, dates.slice(3, 4));
    tally("DateTimeFormat", tag, { dateStyle: "short", timeStyle: "medium" }, dates);
  }
  return { count, wrong, samples: expected };
}
