const KANJI = globalThis.__liquid_kanji;
const NEXT = "\ue000", SECOND = "\ue001", THIRD = "\ue002";
const TAILORED = {
  ar: "ء<<أ<<ؤ<<إ<<ئ<<ا ة<<ت ى<<ي", bn: "ঔ<ং<ঃ<ঁ", cs: "c<č h<ch r<ř s<š z<ž", da: "d<<đ<<ð y<<ü<<ű ʖ<æ<<ä<ø<<ö<<ő<å<<<aa", es: "n<ñ", fi: "d<<đ<<ð g<<ǥ n<<ŋ t<<ŧ y<<ü z<<ʒ ʖ<å<ä<<æ<ö<<ø",
  hr: "c<č<ć d<dž<đ l<lj n<nj s<š z<ž", hu: "c<cs d<dz<dzs g<gy l<ly n<ny o<ö<<ő s<sz t<ty u<ü<<ű z<zs", nb: "d<<đ<<ð y<<ü<<ű ʖ<æ<<ä<<ę<ø<<ö<<ő<<œ<å<<<aa", pl: "a<ą c<ć e<ę l<ł n<ń o<ó s<ś z<ź<ż",
  ro: "a<ă<â i<î s<ş<<<ș t<ţ<<<ț", sk: "a<ä c<č h<ch o<ô r<ř s<š z<ž", sv: "d<<đ<<ð y<<ü<<ű ʖ<å<ä<<æ<<ę<ö<<ø<<ő<<œ<<ô", th: "ฮ<ํ ไ<ฺ ๎<<์", tr: "c<ç g<ğ h<ı o<ö s<ş u<ü", uk: "г<ґ", vi: "a<ă<â d<đ e<ê o<ô<ơ u<ư",
};
const APART = { ar: [["آ", "اء"]], da: [["þ", "th"]], nb: [["þ", "th"]], sv: [["þ", "th"]] };
const INDIC = ["ॐ", "ෟ"], CYRILLIC = ["а", "ӏ"], LATIN = ["a", "ʭ"], HANS = [1e6, 3e6];
const FIRST = {
  ar: [["ء", "ے"]], bg: [CYRILLIC], bn: [["ঀ", "ৗ"], INDIC], el: [["α", "ϸ"]], he: [["א", "ת"]], hi: [INDIC], hr: [LATIN, CYRILLIC],
  ja: [LATIN, ["あ", "ン"], HANS], ko: [["ᄀ", "ᇿ"], HANS], ru: [CYRILLIC], th: [["ก", "ๅ"]], uk: [CYRILLIC], zh: [HANS],
};
const PLACED = { ko: "Korean", zh: "Chinese" };
const CORE = /[\u4e00-\u9fff\ufa0e\ufa0f\ufa11\ufa13\ufa14\ufa1f\ufa21\ufa23\ufa24\ufa27-\ufa29]/;
const KINDS = [[1, /[\uff01-\uff5e\uffe0-\uffe6]/], [3, /[\u{1d400}-\u{1d7ff}]/u], [4, /[\u2460-\u24ff\u3200-\u33ff]/], [40, /[ªº²³¹\u02b0-\u02b8\u02e0-\u02e4\u1d2c-\u1d61\u1d78\u1d9b-\u1dbf\u2070-\u207f]/], [41, /[\u1d62-\u1d6a\u2080-\u209c\u2c7c]/], [2, /./su]];
const UPPER = 8;
const SPLIT = 1000;
const LONG = -0.5;
const BAND = 1e7;
const MOST_KEYS = 5000;

function unrolled(text) {
  const chars = [];
  let [mark, ranged] = ["", false];
  for (const char of text) {
    if (char === NEXT) ranged = true;
    else if (char === SECOND || char === THIRD) mark = char;
    else {
      for (let code = ranged ? chars.at(-1)[0].codePointAt(0) + 1 : Infinity; code < char.codePointAt(0); code++) chars.push([String.fromCodePoint(code), ""]);
      chars.push([char, mark]);
      [mark, ranged] = ["", false];
    }
  }
  return chars;
}

const WEIGHTS = new Map();
{
  let weight = [0, 1, 0];
  for (const [char, mark] of unrolled(ORDER.letters)) {
    const [first, second, third] = weight;
    weight = mark === THIRD ? [first, second, third + 0.01] : mark === SECOND ? [first, second + 0.001, 0] : [first + 1, 1, 0];
    WEIGHTS.set(char, weight);
  }
  let second = 2;
  for (const [char, mark] of unrolled(ORDER.marks)) WEIGHTS.set(char, [0, mark ? second : ++second, 0]);
  for (const [char] of unrolled(ORDER.silent)) WEIGHTS.set(char, null);
}
const SPREAD = new Map(ORDER.spread.match(/.../gsu).map((three) => [[...three][0], [...three].slice(1).join("")]));
const [SIGNS, ZERO, LETTERS] = ["`", "0", "a"].map((char) => WEIGHTS.get(char)[0]);

const DIGITS = [..."0123456789"].map((char) => WEIGHTS.get(char)[0]);
const ROWS = ["あかさたなはまやらわぁゃゎゕ", "いきしちにひみりゐぃ", "うくすつぬふむゆるぅっゅ", "えけせてねへめれゑぇゖ", "おこそとのほもよろをぉょ"];
const AGAIN = "\ue000";
const plainly = (text) => text.replace(/[ァ-ヶヽヾ]/g, (one) => String.fromCharCode(one.charCodeAt(0) - 0x60));
const bare = (letter) => letter.normalize("NFD")[0];
const kana = (text) => plainly(
  text.replace(/[\uff01-\uff6f\uff71-\uff9d\uffa0-\uffee]+/g, (wide) => wide.replaceAll("￣", " ").normalize("NFKC")).normalize("NFC")
    .replace(/(?<=([ぁ-ゖ]))[ゝゞ]|(?<=([ァ-ヺ]))[ヽヾ]/g, (sign, one, other) => AGAIN + bare(one ?? other) + sign.normalize("NFD").slice(1))
    .replace(/([ぁ-ゖァ-ヺ])ー/g, (both, one) => {
      const vowel = ROWS.find((row) => row.includes(plainly(bare(one))))?.[0];
      return vowel ? one + AGAIN + vowel : both;
    }),
);
const collations = new Map();
function collationOf(language) {
  if (collations.has(language)) return collations.get(language);
  const own = new Map();
  for (const rule of (TAILORED[language] ?? "").split(" ").filter(Boolean)) {
    const [anchor, ...steps] = rule.split(/(<+)/);
    let weight = own.get(anchor) ?? WEIGHTS.get(anchor);
    for (let at = 0; at < steps.length; at += 2) {
      const [first, second, third] = weight;
      weight = steps[at] === "<" ? [first + 0.01, 1, 0] : steps[at] === "<<" ? [first, second + 0.5, 0] : [first, second, third + 0.01];
      own.set(steps[at + 1], weight);
    }
  }
  if (language === "ja") own.set("ゝ", [WEIGHTS.get("ー")[0] - 0.01, 1, 0]);
  if (language === "ja") [...KANJI()].forEach((char, at) => own.set(char, [HANS[0] + at, 1, 0]));
  const long = [...own.keys()].filter((text) => text.length > 1).sort((one, other) => other.length - one.length);
  const ranges = (FIRST[language] ?? []).map((ends) => ends.map((end) => (typeof end === "string" ? WEIGHTS.get(end)[0] : end)));
  const spread = new Map([...SPREAD, ...(APART[language] ?? [])]);
  const made = { language, spread, own, long, ranges, keys: new Map(), pieces: new Map() };
  collations.set(language, made);
  return made;
}

const lowered = (char, language) => (language !== "tr" ? char.toLowerCase() : char === "I" ? "ı" : char === "İ" ? "i" : char.toLowerCase());

function matched(pattern, text, at) {
  pattern.lastIndex = at;
  return pattern.exec(text)?.[0];
}

const units = (weight) => {
  const whole = Math.floor(weight % BAND);
  return String.fromCharCode(1 + Math.floor(weight / BAND), whole >> 15, whole & 0x7fff, Math.round((weight % 1) * 100));
};

const fine = (weight) => {
  const tenths = Math.floor(weight * 10 + 1e-6);
  return String.fromCharCode(tenths, Math.max(Math.round((weight * 10 - tenths) * 1000), 0));
};

class Key {
  first = "";
  second = "";
  third = "";
  upper = "";
  han = false;
  #hidden = false;
  #again = 0;

  constructor(collation, ignorePunctuation) {
    Object.assign(this, { collation, ignorePunctuation });
  }

  known(char) {
    return this.collation.own.get(char) ?? WEIGHTS.get(char);
  }

  add([first, second, third], upper, kind) {
    if (first === 0 ? this.#hidden : this.ignorePunctuation && first < SIGNS) {
      this.#hidden = true;
      return;
    }
    this.#hidden = false;
    if (first > 0) {
      const { ranges } = this.collation;
      const at = first < LETTERS ? -1 : ranges.findIndex(([from, to]) => first >= from && first < to + 1);
      this.first += units(first < LETTERS ? first : (at < 0 ? ranges.length + 1 : at + 1) * BAND + first);
      this.upper += String.fromCharCode(48 + upper * 10);
    }
    this.second += fine(second);
    this.third += String.fromCharCode(Math.round((third + kind + upper * UPPER + 1) * 100));
  }

  write(char, kind) {
    const { language, spread, own } = this.collation;
    if (char === AGAIN) {
      this.#again = LONG;
      return;
    }
    const lower = lowered(char, language);
    const weight = own.get(lower) ?? (spread.has(lower) ? undefined : WEIGHTS.get(lower));
    const upper = lower === char ? 0 : 1;
    if (weight === null) return;
    if (weight) {
      this.add(weight, upper, kind + this.#again);
      this.#again = 0;
    } else if (spread.has(lower)) {
      const [one, other] = spread.get(lower);
      this.add(this.known(one), upper, 2);
      if (SPREAD.has(lower)) this.add([0, SPLIT, 0], 0, 2);
      this.add(this.known(other), upper, 2);
    } else if (char.normalize("NFD") !== char) this.cluster(char.normalize("NFD"), kind);
    else if (char.normalize("NFKD") !== char) this.cluster(char.normalize("NFKD"), KINDS.find(([, chars]) => chars.test(char))[0]);
    else {
      const han = /\p{Unified_Ideograph}/u.test(char);
      if (han) this.han = true;
      this.add([(CORE.test(char) ? 1 : han ? 2 : 3) * 1e6 + char.codePointAt(0), 1, 0], 0, kind);
    }
  }

  cluster(chars, kind) {
    const parts = [];
    for (const char of chars) {
      const joins = (at) => {
        const both = at < parts.length ? (parts[at] + char).normalize("NFC") : "";
        if ([...both].length !== 1 || !this.known(lowered(both, this.collation.language))) return false;
        parts[at] = both;
        return true;
      };
      if (!joins(0) && !joins(parts.length - 1)) parts.push(char);
    }
    for (const char of parts) this.write(char, kind);
  }

  number(digits) {
    const value = [...digits].map((digit) => Math.max(DIGITS.indexOf(this.known(digit.normalize("NFKD"))?.[0]), 0)).join("").replace(/^0+/, "");
    this.first += units(ZERO - 0.01) + String.fromCharCode(value.length) + value;
    this.second += fine(1);
    this.third += "\0";
    this.upper += "0";
  }

  joined(text, at) {
    const { long, language } = this.collation;
    for (const one of long) {
      const written = text.slice(at, at + one.length);
      if (lowered(written, language) !== one || (/\p{Ll}\p{Lu}/u.test(written) && !/^(?:cs|sk)$/.test(language))) continue;
      this.add(this.collation.own.get(one), [...written].filter((char) => char !== char.toLowerCase()).length / one.length, 0);
      return one.length;
    }
    return 0;
  }

  letter(found) {
    if (/^[เ-ไເ-ໄ][^\p{M}]/u.test(found)) [...found].reverse().forEach((char) => this.write(char, 0));
    else this.cluster(found.normalize("NFD"), 0);
  }
}

function keyOf(collation, given, { numeric, ignorePunctuation }) {
  const { keys, pieces, long, language } = collation;
  const name = `${numeric ? 1 : 0}${ignorePunctuation ? 1 : 0}${given}`;
  const kept = keys.get(name);
  if (kept) return kept;
  const text = language === "ja" ? kana(given) : given.normalize("NFC");
  const key = new Key(collation, ignorePunctuation);
  for (let at = 0; at < text.length; ) {
    const code = text.charCodeAt(at);
    const joined = long.length > 0 && key.joined(text, at);
    const digits = numeric && !joined && (code < 58 ? code > 47 : code > 0x65f) && matched(/\p{Nd}+/uy, text, at);
    if (digits) key.number(digits);
    if (joined || digits) {
      at += joined || digits.length;
      continue;
    }
    const found = code < 0x300 && !(text.charCodeAt(at + 1) >= 0x300) ? text[at] : matched(/(?:[เ-ไ][ก-ฮ]|[ເ-ໄ][ກ-ຮໜໝ]|.\p{M}*)/suy, text, at);
    at += found.length;
    if (ignorePunctuation || language === "ja") {
      key.letter(found);
      continue;
    }
    if (!pieces.has(found)) {
      if (pieces.size >= MOST_KEYS) pieces.clear();
      const piece = new Key(collation, false);
      piece.letter(found);
      pieces.set(found, piece);
    }
    const piece = pieces.get(found);
    for (const level of ["first", "second", "third", "upper"]) key[level] += piece[level];
    key.han ||= piece.han;
  }
  if (keys.size >= MOST_KEYS) keys.clear();
  keys.set(name, key);
  return key;
}

const apart = (one, other) => (one < other ? -1 : one > other ? 1 : 0);

function orderRules(language, given) {
  const options = asOptions(given);
  const asked = (typeof language === "string" ? [language] : [...(language ?? [])]).map(String);
  const wishes = asked[0]?.match(/-u-(.*)$/)?.[1] ?? "";
  const { tag } = languageOf(language === undefined ? undefined : asked.map((one) => one.replace(/-u-.*$/, "")));
  const wish = (key) => wishes.match(new RegExp(`(?:^|-)${key}(?:-(\\w{3,}))?(?=-|$)`));
  const kind = wish("co")?.[1] ?? options.collation;
  if (kind !== undefined && kind !== "default" && kind !== "standard") absent(`order "${kind}"`, "leave it out");
  if (choose(options, "usage", ["sort", "search"], "sort") === "search") absent('order for "search"', 'use sensitivity: "base"');
  const numeric = options.numeric ?? (wish("kn") ? wish("kn")[1] !== "false" : false);
  const caseFirst = choose(options, "caseFirst", ["upper", "lower", "false"], wish("kf")?.[1] ?? (tag.startsWith("da") ? "upper" : "false"));
  const sensitivity = choose(options, "sensitivity", ["base", "accent", "case", "variant"], "variant");
  return { collation: collationOf(tag.slice(0, 2)), backwards: tag === "fr-CA", numeric: Boolean(numeric), caseFirst, sensitivity, ignorePunctuation: Boolean(options.ignorePunctuation ?? tag.startsWith("th")) };
}

function ordered(one, other, rules) {
  if (one === other) return 0;
  const { collation, sensitivity, caseFirst } = rules;
  const [mine, theirs] = [one, other].map((text) => keyOf(collation, text, rules));
  if (PLACED[collation.language] && mine.han && theirs.han) {
    let at = 0;
    while (at < mine.first.length && mine.first.slice(at, at + 4) === theirs.first.slice(at, at + 4)) at += 4;
    if ([mine, theirs].every(({ first }) => at < first.length && (first.charCodeAt(at + 1) << 15) + first.charCodeAt(at + 2) >= HANS[0])) absent(`order for ${PLACED[collation.language]} characters`, "sort by a reading written beside them");
  }
  const cased = ({ upper }) => (caseFirst === "upper" ? upper.replace(/./gs, (big) => String.fromCharCode(0x7f - big.charCodeAt(0))) : upper);
  const seconds = ({ second }) => (rules.backwards ? (second.match(/../gs) ?? []).reverse().join("") : second);
  return apart(mine.first, theirs.first)
    || (sensitivity === "accent" || sensitivity === "variant" ? apart(seconds(mine), seconds(theirs)) : 0)
    || (sensitivity === "case" || (sensitivity === "variant" && caseFirst !== "false") ? apart(cased(mine), cased(theirs)) : 0)
    || (sensitivity === "variant" ? apart(mine.third, theirs.third) : 0);
}

const usualOrder = new Map();
method(String.prototype, "localeCompare", function localeCompare(other, language, options) {
  const plain = options === undefined && (language === undefined || typeof language === "string");
  if (!plain) return ordered(String(this), String(other), orderRules(language, options));
  if (!usualOrder.has(language)) usualOrder.set(language, orderRules(language));
  return ordered(String(this), String(other), usualOrder.get(language));
});
function Collator(language, options) {
  const rules = orderRules(language, options);
  return Object.assign(Object.create(Collator.prototype), { compare: (one, other) => ordered(String(one), String(other), rules) });
}
Collator.prototype.resolvedOptions = () => absent("Intl.Collator.resolvedOptions", "use compare");
Collator.supportedLocalesOf = Intl.NumberFormat.supportedLocalesOf;
method(Intl, "Collator", Collator);
