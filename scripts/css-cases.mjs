import { createHash } from "node:crypto";

export function casesOf(file, text, shared) {
  return text.split(/^=== /m).slice(1).map(block => {
    const [head, ...lines] = block.split("\n");
    const [name, ...words] = head.split(" ");
    const [whole, view, chrome = "", script = ""] = lines.join("\n").split(/^---$/m);
    const [css, ...more] = whole.split(/^--- (.+\.css)$/m);
    const sheets = more.flatMap((held, at) => at % 2 ? [] : [[held, more[at + 1]]]);
    const options = Object.fromEntries(words.map(word => {
      const at = word.indexOf("=");
      return at < 0 ? [word, true] : [word.slice(0, at), word.slice(at + 1)];
    }));
    const step = Number(options.paint ?? 1);
    if (!Number.isFinite(step) || step <= 0) throw new Error(`${file} ${name}: paint=${options.paint} is no distance between two points`);
    const mark = createHash("sha256").update(shared + block.trimEnd()).digest("hex").slice(0, 8);
    return { file, name, css, sheets, view: view.trim(), chrome, script, options, mark };
  });
}

export function filesOf(names, all) {
  const unknown = names.filter(name => !all.includes(`${name}.txt`));
  if (unknown.length > 0) throw new Error(`no cases are named ${unknown.join(", ")}`);
  return all.filter(file => names.length === 0 || names.includes(file.replace(".txt", ""))).sort();
}

export const pictureOf = ({ file, name }, { width, dark, time, scale, engine }) =>
  [file.replace(".txt", ""), name, width, ...dark ? ["dark"] : [], ...time === null ? [] : [`at-${time}`], `${scale}x`, engine, "png"].join(".");
