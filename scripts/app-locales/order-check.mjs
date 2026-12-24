export function compareOrder({ code, tags }) {
  const native = Intl.Collator;
  const chars = (from, to) => Array.from({ length: to - from + 1 }, (_, index) => String.fromCodePoint(from + index)).filter(char => /[^\p{Cn}\p{Cc}\p{Cs}]/u.test(char));
  const LATIN = [...chars(0x41, 0x5a), ...chars(0x61, 0x7a), ...chars(0x61, 0x7a), ...chars(0xc0, 0x17f)];
  const WORDS = {
    plain: [...chars(0x20, 0x7e), ...LATIN, ..."–—“”„’…€£·"], latin: LATIN, digits: [..."0123456789", ..."0123", ..."ab .-"], cyrillic: chars(0x400, 0x45f), greek: chars(0x386, 0x3ce), hebrew: [...chars(0x5d0, 0x5ea), ...chars(0x5b0, 0x5bc)],
    arabic: [...chars(0x621, 0x64a), ...chars(0x64b, 0x652), "پ", "چ", "گ"], hindi: chars(0x901, 0x96f), bengali: chars(0x981, 0x9ef), thai: [...chars(0xe01, 0xe2e), ...chars(0xe30, 0xe39), ...chars(0xe40, 0xe4e)], kana: [...chars(0x3041, 0x3096), ...chars(0x30a1, 0x30f6), "ー", "ー", "ー"], hangul: chars(0xac00, 0xac80), han: chars(0x4e00, 0x4e40),
    signs: [...chars(0x21, 0x2f), ...chars(0x3a, 0x40), ...chars(0xa1, 0xbf), ...chars(0x2010, 0x2027), ...chars(0x2190, 0x21ff), ...chars(0x20a0, 0x20bf), "a"], pictures: [...chars(0x1f300, 0x1f340), "a", "B", "1"], wide: [...chars(0xff01, 0xff5e), "a", "A", "b", "1"], small: [..."ﬁ²³①⑫½™℃ⅣａＡaA1b"], hungarian: [..."cCsSdDzZgGyYlLnNtTaáöőüű"], czech: [..."cChHiIzZžčř"], croatian: [..."dDžŽlLjJnNaA"],
    japanese: [...chars(0x3041, 0x3094), ...chars(0x30a1, 0x30fa), ...chars(0xff66, 0xff9f), ..."ーーーーーゝゞヽヾ々々〆￣　Ａａ１aA1東日鷗亜"],
    numerals: [...chars(0x3021, 0x3029), ...chars(0x3038, 0x303a), ..."〇〇〇〻a1"], repeats: [..."ゝゞヽヾ々〻かがカガａa"],
  };
  let seed = 7;
  const pick = list => list[(seed = (seed * 48271) % 2147483647) % list.length];
  const word = list => Array.from({ length: 1 + (seed >> 5) % 4 }, () => pick(list)).join("");
  const rows = Array.from({ length: 69 }, (_, row) => Array.from({ length: 94 }, (_, cell) => [0xb0 + row, 0xa1 + cell]));
  const before = Object.getOwnPropertyDescriptor(globalThis, "__liquid_kanji");
  globalThis.__liquid_kanji = () => new TextDecoder("euc-jp").decode(new Uint8Array(rows.flat(2))).replaceAll("\ufffd", "");
  try {
    new Function(code)();
  } finally {
    if (before) Object.defineProperty(globalThis, "__liquid_kanji", before);
    else delete globalThis.__liquid_kanji;
  }
  const wrong = [];
  let count = 0;
  const HANS = /^(?:ko|zh)/;
  const SETS = [{}, {}, {}, { sensitivity: "base" }, { sensitivity: "accent" }, { sensitivity: "case" }, { numeric: true }, { caseFirst: "upper" }, { caseFirst: "lower" }, { ignorePunctuation: true }];
  for (const tag of tags) for (const options of SETS) {
    const [theirs, mine] = [new native(tag, options), new Intl.Collator(tag, options)];
    for (const [name, list] of Object.entries(WORDS)) {
      if (/^(?:han|numerals|repeats)$/.test(name) && HANS.test(tag) || name === "japanese" && !tag.startsWith("ja") || options.numeric && /bengali|hindi|thai|wide/.test(name)) continue;
      for (let turn = 0; turn < (name === "japanese" ? 3000 : 60); turn++) {
        const start = turn % 3 === 0 ? word(list) : "";
        const [one, other] = [start + word(list), start + (turn % 5 === 0 ? word(WORDS.latin) : word(list))];
        count++;
        const [want, have] = [Math.sign(theirs.compare(one, other)), mine.compare(one, other)];
        if (want !== have) wrong.push([tag, name, JSON.stringify(options), one, other, want, have]);
      }
    }
  }
  return { count, wrong };
}
