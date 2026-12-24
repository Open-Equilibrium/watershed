export function ordered() {
  const by = sensitivity => new Intl.Collator("en-US", { sensitivity }).compare;
  const [base, accent, whole] = ["base", "accent", "variant"].map(by);
  const MORE = ["Zyyy", "Zinh", "Latn", "Grek", "Cyrl", "Geor", "Armn", "Hebr", "Arab", "Deva", "Beng", "Guru", "Gujr", "Orya", "Taml", "Telu", "Knda", "Mlym", "Sinh", "Thai", "Laoo", "Tibt", "Mymr", "Khmr", "Ethi", "Hira", "Kana", "Bopo", "Hang"];
  const SCRIPTS = new RegExp(`^(?:${MORE.map(name => `\\p{Script=${name}}`).join("|")})$`, "u");
  const [NEXT, SECOND, THIRD] = ["\ue000", "\ue001", "\ue002"];
  const known = [];
  for (let code = 0x20; code < 0x1fc00; code++) {
    if (code >= 0x3400 && code < 0xa000 || code >= 0xac00 && code < 0xf900) continue;
    const char = String.fromCodePoint(code);
    if (/[\p{Cn}\p{Cc}\p{Cs}]/u.test(char) || /[ゝゞヽヾ]/.test(char) || !SCRIPTS.test(char) && !/[々〆〇〡-〩〸-〻]/.test(char) || char.toLowerCase() !== char) continue;
    known.push(char);
  }
  const blank = known.filter(char => base(char, "") === 0);
  const silent = blank.filter(char => whole(`a${char}`, "a") === 0);
  const marks = blank.filter(char => !silent.includes(char) && char.normalize("NFD") === char).sort((one, other) => whole(`a${one}`, `a${other}`) || one.codePointAt(0) - other.codePointAt(0));
  const letters = known.filter(char => !blank.includes(char));
  const latin = [..."abcdefghijklmnopqrstuvwxyz"];
  const pairs = latin.flatMap(one => latin.map(other => one + other));
  const spread = new Map();
  const single = letters.filter(char => {
    const parts = char.normalize("NFKD");
    const bare = char.normalize("NFD").replace(/(?<=.)\p{M}+$/u, "");
    if (parts !== char && parts !== char.normalize("NFD") && base([...parts].join("\u034f"), char) === 0) return false;
    if (bare !== char && base(bare, char) === 0) return false;
    if (!/\p{Script=Latn}/u.test(char)) return true;
    const pair = pairs.find(two => base(two, char) === 0);
    if (pair) spread.set(char, pair);
    return !pair;
  });
  single.sort((one, other) => whole(one, other) || one.codePointAt(0) - other.codePointAt(0));
  const write = (list, sign) => {
    let text = "";
    let run = 0;
    for (const [at, char] of list.entries()) {
      const mark = at === 0 ? "" : sign(list[at - 1], char);
      const follows = at > 0 && mark === "" && char.codePointAt(0) === list[at - 1].codePointAt(0) + 1;
      const goes = at + 1 < list.length && sign(char, list[at + 1]) === "" && list[at + 1].codePointAt(0) === char.codePointAt(0) + 1;
      run = follows ? run + 1 : 0;
      if (!follows) text += mark + char;
      else if (!goes) text += (run > 1 ? NEXT : "") + char;
    }
    return text;
  };
  return {
    letters: write(single, (one, other) => (base(one, other) !== 0 ? "" : accent(one, other) !== 0 ? SECOND : THIRD)),
    marks: write(marks, (one, other) => (whole(`a${one}`, `a${other}`) === 0 ? THIRD : "")),
    silent: write(silent.sort((one, other) => one.codePointAt(0) - other.codePointAt(0)), () => ""),
    spread: [...spread].map(([char, pair]) => char + pair).join(""),
  };
}
