export const CHROMIUM = ["--force-color-profile=srgb", "--font-render-hinting=none", "--disable-lcd-text"];

export function measure() {
  const round = value => Math.round(value * 100) / 100;
  const out = [];
  const lines = element => {
    const found = [];
    for (const node of element.childNodes) {
      if (node.nodeType !== 3) continue;
      for (const { index, 0: word } of node.data.matchAll(/\S+/g)) {
        const range = document.createRange();
        range.setStart(node, index);
        range.setEnd(node, index + word.length);
        for (const { left, top, right, bottom } of range.getClientRects()) {
          const last = found.at(-1);
          if (last && Math.abs(last[1] - top) < 1 && left >= last[0]) last[2] = right;
          else found.push([left, top, right, bottom]);
        }
      }
    }
    return found.map(([left, top, right, bottom]) => [left, top, right - left, bottom - top].map(round).join(" "));
  };
  const visit = (element, depth) => {
    const { left, top, width, height } = element.getBoundingClientRect();
    const shown = element.getClientRects().length > 0 && element.checkVisibility();
    const name = [element.localName, ...element.classList].join(".");
    const { textOverflow, webkitLineClamp } = getComputedStyle(element);
    const whole = textOverflow === "clip" && webkitLineClamp === "none";
    const text = shown && whole && !element.matches("textarea, select, option, details:not([open])") ? lines(element) : [];
    out.push(`${" ".repeat(depth)}${name} ${shown ? [left, top, width, height].map(round).join(" ") : "-"}${text.length ? ` | ${text.join(", ")}` : ""}`);
    if (!element.matches("svg, select")) for (const child of element.querySelectorAll(":scope > :not(br)")) visit(child, depth + 1);
  };
  for (const element of document.body.children) visit(element, 0);
  return out;
}
