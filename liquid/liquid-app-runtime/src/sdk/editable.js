const EDITS = new Set([true, "", "true", "plaintext-only"]);
const HOLDS_NOTHING = words("input textarea select option optgroup datalist progress meter img br wbr hr canvas button details dialog table thead tbody tfoot tr");

function Written({ text, ...props }) {
  const [field, held] = [useRef(null), useRef({ text, turn: 0 })];
  if (held.current.text !== text) {
    const turn = held.current.turn + Number(field.current?.value !== text);
    held.current = { text, turn };
  }
  return { type: "textarea", props: { ...props, key: held.current.turn, ref: field, defaultValue: text, className: "-liquid-editable" }, children: [] };
}

function editable(type, props, children) {
  if (HOLDS_NOTHING.has(type)) throw new Error(`<${type}> takes no contentEditable; put it on a <div>, <p> or <span>`);
  const parts = children.flat(Infinity).filter((part) => part !== null && part !== undefined && typeof part !== "boolean");
  if (parts.some((part) => typeof part === "object" || typeof part === "function")) throw new Error(`<${type} contentEditable> holds only text; edit formatted text as Markdown in a <textarea>`);
  return [{ type: Written, props: { text: parts.join(""), "aria-label": props["aria-label"], "aria-labelledby": props["aria-labelledby"], spellCheck: props.spellCheck }, children: [] }];
}

const writes = (node) => EDITS.has(node.props?.contentEditable);
