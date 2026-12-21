export const LANGUAGES = {
  "en-US": "en", "en-GB": "en-GB", "en-CA": "en-CA", "en-AU": "en-AU", "en-IE": "en-IE", "de-DE": "de", "de-AT": "de-AT", "de-CH": "de-CH",
  "fr-FR": "fr", "fr-CH": "fr-CH", "es-ES": "es", "es-MX": "es-MX", "it-IT": "it", "nl-NL": "nl", "pl-PL": "pl", "pt-BR": "pt",
  "pt-PT": "pt-PT", "sv-SE": "sv", "da-DK": "da",
};

export function collect(locales) {
  const WORDS = [undefined, "short", "long", "narrow"], NUMBERS = [undefined, "numeric", "2-digit"];
  const CYCLES = [{}, { hour12: true }, { hour12: false }];
  const at = (month = 2, day = 5, hour = 2) => Date.UTC(2023, month, day, hour, 4, 6);
  const range = (count, make) => Array.from({ length: count }, (_, index) => make(index));

  function language(locale) {
    const parts = (options, time) => new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }).formatToParts(time);
    const part = (options, time, type) => parts(options, time).find(one => one.type === type).value;
    const [months, weekdays, patterns] = [[], [], []];
    const known = (list, value) => {
      if (!list.includes(value)) list.push(value);
      return list.indexOf(value);
    };
    const wide = (value, one, two) => (value.length > 1 ? two : one);
    function pattern(options) {
      const tokens = {
        day: value => wide(value, "d", "D"),
        year: value => (value.length > 2 ? "y" : "Y"),
        month: value => (/^\d+$/.test(value) ? wide(value, "m", "M") : `n${known(months, range(12, month => part(options, at(month), "month")).join(","))}`),
        weekday: () => `w${known(weekdays, range(7, day => part(options, at(0, day + 1), "weekday")).join(","))}`,
        hour: value => {
          const night = part(options, at(2, 5, 0), "hour");
          return wide(value, ...(night === "12" ? ["h", "H"] : night === "24" ? ["q", "Q"] : ["k", "K"]));
        },
        minute: value => wide(value, "i", "I"),
        second: value => wide(value, "s", "S"),
        dayPeriod: () => "a",
        literal: value => value.replace(/[A-Za-z][^']*/g, "'$&'"),
      };
      return parts(options, at()).map(({ type, value }) => tokens[type](value)).join("");
    }
    const index = options => known(patterns, options === null ? "" : pattern(options)).toString(36).padStart(2, "0");
    const text = (options, time = at()) => new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }).format(time);
    const glues = [];
    function glue(date, time) {
      const [whole, first, last] = [text({ ...date, ...time }), text(date), text(time)];
      const between = whole.startsWith(first) && whole.endsWith(last) ? whole.slice(first.length, whole.length - last.length) : ", ";
      return known(glues, between);
    }
    let [dates, joins, times] = ["", "", ""];
    for (const weekday of WORDS) for (const year of NUMBERS) for (const month of [undefined, "numeric", "2-digit", "short", "long", "narrow"]) for (const day of NUMBERS) {
      const options = { weekday, year, month, day };
      const none = !weekday && !year && !month && !day;
      dates += index(none ? null : options);
      joins += none ? "0" : glue(options, { hour: "numeric", minute: "numeric" });
    }
    for (const cycle of CYCLES) for (const hour of NUMBERS) for (const minute of NUMBERS) for (const second of NUMBERS)
      times += index(hour || minute || second ? { hour, minute, second, ...cycle } : null);
    const STYLES = [undefined, "full", "long", "medium", "short"];
    let [styles, odd] = ["", ""];
    for (const cycle of CYCLES) for (const dateStyle of STYLES) for (const timeStyle of [undefined, "medium", "short"]) styles += index(dateStyle || timeStyle ? { dateStyle, timeStyle, ...(timeStyle && cycle) } : null);
    for (const weekday of WORDS.slice(1)) for (const cycle of CYCLES) for (const hour of NUMBERS) for (const minute of NUMBERS) for (const second of NUMBERS)
      odd += index(hour || minute || second ? { weekday, hour, minute, second, ...cycle } : null);

    const number = (options, value) => new Intl.NumberFormat(locale, options).formatToParts(value);
    const NUMERIC = ["integer", "group", "decimal", "fraction", "compact"];
    const shape = (options, value) => {
      const all = number(options, value);
      const inside = all.map(({ type }) => NUMERIC.includes(type));
      const [first, last] = [inside.indexOf(true), inside.lastIndexOf(true)];
      const shown = { currency: () => "¤", minusSign: () => "-" };
      return all.map(({ type, value: text }, place) => (place === first ? "#" : place > first && place <= last ? "" : (shown[type]?.() ?? text))).join("");
    };
    const signs = options => {
      const all = number(options, 1234567.5);
      return [all.find(one => one.type === "decimal").value, all.find(one => one.type === "group")?.value ?? ""].join("");
    };
    const money = (currency, currencyDisplay = "symbol") => number({ style: "currency", currency, currencyDisplay }, 1).find(one => one.type === "currency").value;
    const currencies = Intl.supportedValuesOf("currency");
    const named = display => currencies.map(code => [code, money(code, display)]);
    const shapes = options => [1, -1].map(value => shape(options, value * (options.notation ? 5e6 : 1)));
    const priced = notation => [...shapes({ style: "currency", currency: "EUR", currencyDisplay: "narrowSymbol", notation }), ...shapes({ style: "currency", currency: "EUR", currencyDisplay: "code", notation })];
    const compact = range(12, power => {
      const all = [1, 2, 5, 9].map(first => number({ notation: "compact" }, first * 10 ** (power + 3)));
      const texts = new Set(all.map(one => one.filter(({ type }) => type === "literal" || type === "compact").map(({ value }) => value).join("")));
      const whole = all[0].filter(({ type }) => type === "integer").map(({ value }) => value).join("");
      return [power + 4 - whole.length, ...texts].join("");
    });
    return {
      number: signs({ minimumFractionDigits: 1 }),
      money: signs({ style: "currency", currency: "EUR", minimumFractionDigits: 1 }),
      least: number({}, 1234).some(({ type }) => type === "group") ? "1" : "2",
      minus: number({}, -1)[0].value,
      percent: [...shapes({ style: "percent" }), ...shapes({ style: "percent", notation: "compact" })].join("|"),
      currency: [...priced(), ...priced("compact")].join("|"),
      symbols: named("symbol").filter(([code, symbol]) => code !== symbol).map(pair => pair.join("")).join("|"),
      narrow: named("narrowSymbol").filter(([code, symbol]) => symbol !== money(code)).map(pair => pair.join("")).join("|"),
      compact: compact.join("|"),
      half: [2, 14].map(hour => part({ hour: "numeric", hour12: true }, at(2, 5, hour), "dayPeriod")).join("|"),
      months: months.join("|"), weekdays: weekdays.join("|"), patterns: patterns.join("|"), glues: glues.join("|"),
      dates, joins, times, styles, odd,
    };
  }

  const digits = Intl.supportedValuesOf("currency").map(currency => [currency, new Intl.NumberFormat("en", { style: "currency", currency }).resolvedOptions().maximumFractionDigits]);
  return {
    languages: Object.fromEntries(Object.entries(locales).map(([tag, locale]) => [tag, language(locale)])),
    digits: digits.filter(([, count]) => count !== 2).map(pair => pair.join("")).join("|"),
  };
}
