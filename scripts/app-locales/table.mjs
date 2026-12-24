const TAGS = [
  "ar", "ar-EG", "bg-BG", "bn-BD", "ca-ES", "cs-CZ", "da-DK", "de-AT", "de-CH", "de-DE", "el-GR", "en-AU", "en-CA", "en-GB", "en-IE", "en-IN", "en-NZ", "en-PH", "en-US", "en-ZA",
  "es-AR", "es-ES", "es-MX", "fi-FI", "fr-CA", "fr-CH", "fr-FR", "he-IL", "hi-IN", "hr-HR", "hu-HU", "id-ID", "it-IT", "ja-JP", "ko-KR", "nb-NO", "nl-BE", "nl-NL", "pl-PL", "pt-BR",
  "pt-PT", "ro-RO", "ru-RU", "sk-SK", "sv-SE", "th-TH", "tr-TR", "uk-UA", "vi-VN", "zh-CN", "zh-TW",
];
export const LANGUAGES = Object.fromEntries(TAGS.map(tag => [tag, tag]));

export function collect(locales) {
  const WORDS = [undefined, "short", "long", "narrow"], NUMBERS = [undefined, "numeric", "2-digit"];
  const CYCLES = [{}, { hour12: true }, { hour12: false }];
  const at = (month = 2, day = 5, hour = 2) => Date.UTC(2023, month, day, hour, 4, 6);
  const range = (count, make) => Array.from({ length: count }, (_, index) => make(index));

  function language(locale) {
    const digits = range(10, digit => new Intl.NumberFormat(locale).format(digit)).join("");
    const latin = text => text.replace(/./gu, one => (digits.includes(one) ? digits.indexOf(one) : one));
    const parts = (options, time) => new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }).formatToParts(time).map(({ type, value }) => ({ type, value: latin(value) }));
    const part = (options, time, type) => parts(options, time).find(one => one.type === type).value;
    const periods = options => range(24, hour => part(options, at(2, 5, hour), "dayPeriod"));
    const half = [2, 14].map(hour => part({ hour: "numeric", hour12: true }, at(2, 5, hour), "dayPeriod"));
    const [months, weekdays] = [[], []];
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
          const [night, late] = [0, 14].map(hour => Number(part(options, at(2, 5, hour), "hour")));
          const token = night === 12 ? "h" : late === 2 ? "j" : night === 24 ? "q" : "k";
          return wide(value, token, token.toUpperCase());
        },
        minute: value => wide(value, "i", "I"),
        second: value => wide(value, "s", "S"),
        dayPeriod: () => (periods(options).join() === range(24, hour => half[Number(hour > 11)]).join() ? "a" : "b"),
        era: value => `'${value}'`,
        literal: value => value.replace(/[A-Za-z]+/g, "'$&'"),
      };
      return parts(options, at()).map(({ type, value }) => tokens[type](value)).join("");
    }
    const text = options => pattern(options);
    function frame(date) {
      const time = { hour: "numeric", minute: "numeric" };
      const [whole, first, last] = [text({ ...date, ...time }), text(date), text(time)];
      return whole.includes(first) && whole.includes(last) ? whole.replace(last, "¤").replace(first, "#") : "#, ¤";
    }
    const [dates, joins, times, styles, odd] = [[], [], [], [], []];
    for (const weekday of WORDS) for (const year of NUMBERS) for (const month of [undefined, "numeric", "2-digit", "short", "long", "narrow"]) for (const day of NUMBERS) {
      const options = { weekday, year, month, day };
      const none = !weekday && !year && !month && !day;
      dates.push(none ? "" : pattern(options));
      joins.push(none ? "" : frame(options));
    }
    for (const cycle of CYCLES) for (const hour of NUMBERS) for (const minute of NUMBERS) for (const second of NUMBERS)
      times.push(hour || minute || second ? pattern({ hour, minute, second, ...cycle }) : "");
    const STYLES = [undefined, "full", "long", "medium", "short"];
    for (const cycle of CYCLES) for (const dateStyle of STYLES) for (const timeStyle of [undefined, "medium", "short"]) styles.push(dateStyle || timeStyle ? pattern({ dateStyle, timeStyle, ...(timeStyle && cycle) }) : "");
    for (const weekday of WORDS.slice(1)) for (const cycle of CYCLES) for (const hour of NUMBERS) for (const minute of NUMBERS) for (const second of NUMBERS)
      odd.push(hour || minute || second ? pattern({ weekday, hour, minute, second, ...cycle }) : "");

    const number = (options, value) => new Intl.NumberFormat(locale, options).formatToParts(value).map(({ type, value: shown }) => ({ type, value: latin(shown) }));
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
    const lead = (all, place) => (all[place - 1]?.type === "literal" ? all[place - 1].value.replace(/[^\u200e\u200f\u061c]/g, "") : "");
    const money = (currency, currencyDisplay = "symbol") => {
      const [all, plain] = [currency, "EUR"].map(code => number({ style: "currency", currency: code, currencyDisplay }, 1));
      const [place, other] = [all, plain].map(list => list.findIndex(({ type }) => type === "currency"));
      if (all.slice(place).some(({ type }) => NUMERIC.includes(type))) return all[place].value;
      const [before, usual] = [lead(all, place), lead(plain, other)];
      return (before.startsWith(usual) ? before.slice(usual.length) : "") + all.slice(place).map(({ value }) => value).join("");
    };
    const currencies = Intl.supportedValuesOf("currency");
    const named = display => currencies.map(code => [code, money(code, display)]);
    const shapes = options => [1, -1].map(value => shape(options, value * (options.notation && options.style !== "percent" ? 5e6 : 1)));
    const priced = notation => [...shapes({ style: "currency", currency: "EUR", currencyDisplay: "narrowSymbol", notation }), ...shapes({ style: "currency", currency: "EUR", currencyDisplay: "code", notation })];
    const compact = range(18, power => {
      const all = [1, 2, 5, 9].map(first => number({ notation: "compact" }, first * 10 ** (power + 3)));
      const texts = new Set(all.map(one => one.slice(0, one.findLastIndex(({ type }) => type === "compact" || type === "integer") + 1).filter(({ type }) => type === "literal" || type === "compact").map(({ value }) => value).join("")));
      const whole = all[0].filter(({ type }) => type === "integer").map(({ value }) => value).join("");
      return power + 4 - whole.length + [...texts].join("~");
    });
    const grouped = style => number({ useGrouping: "always", currency: "EUR", style }, 123456789).filter(({ type }) => type === "integer").map(({ value }) => value.length);
    return {
      digits: digits === "0123456789" ? "" : digits,
      groups: ["decimal", "percent", "currency"].map(style => (grouped(style).at(-2) === 2 ? "2" : "3")).join("|"),
      epoch: String(Number(part({ year: "numeric" }, at(), "year")) - 2023),
      number: signs({ minimumFractionDigits: 1 }),
      money: signs({ style: "currency", currency: "EUR", minimumFractionDigits: 1 }),
      least: number({}, 1234).some(({ type }) => type === "group") ? "1" : "2",
      signs: [number({}, -1).find(({ type }) => type === "minusSign").value, number({ signDisplay: "always" }, 1).find(({ type }) => type === "plusSign").value].join("|"),
      decimal: [...shapes({}), ...shapes({ notation: "compact" })].join("|"),
      percent: [...shapes({ style: "percent" }), ...shapes({ style: "percent", notation: "compact" })].join("|"),
      currency: [...priced(), ...priced("compact")].join("|"),
      symbols: named("symbol").filter(([code, symbol]) => code !== symbol).map(pair => pair.join("")).join("|"),
      narrow: named("narrowSymbol"),
      compact: compact.slice(0, compact.findLastIndex(one => one !== compact.at(-1)) + 2).join("|"),
      nan: new Intl.NumberFormat(locale).format(NaN),
      half: half.join("|"),
      periods: periods({ timeStyle: "short", hour12: true }).map((name, hour, all) => (name === half[Number(hour > 11)] ? "" : name === all[hour - 1] ? "~" : name)).join("|").replace(/^\|+$/, ""),
      months: months.join("|"), weekdays: weekdays.join("|"), dates, times, styles, odd, joins,
    };
  }

  const cuts = Intl.supportedValuesOf("currency").map(currency => [currency, new Intl.NumberFormat("en", { style: "currency", currency }).resolvedOptions().maximumFractionDigits]);
  return {
    languages: Object.fromEntries(Object.entries(locales).map(([tag, locale]) => [tag, language(locale)])),
    digits: cuts.filter(([, count]) => count !== 2).map(pair => pair.join("")).join("|"),
  };
}
