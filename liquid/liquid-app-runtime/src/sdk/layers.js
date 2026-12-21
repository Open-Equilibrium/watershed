const isDialog = (node) => node.type === "dialog";

function show(node, modal) {
  if (!isDialog(node)) throw new Error("only a <dialog> opens with show() or showModal()");
  const { own } = node;
  if (own.open) {
    if (own.modal === modal) return;
    throw new Error("this <dialog> is open already; close() it first");
  }
  Object.assign(own, { open: true, modal, back: view.focused });
  if (modal) view.layers.push(node);
  view.stale = true;
  const first = view.order.find((other) => other !== node && inside(other, node) && takesFocus(other));
  const chosen = view.order.find((other) => inside(other, node) && other.props.autoFocus) ?? first;
  ask(chosen ?? node, "focus", true);
}

const takesFocus = (node) => !isOff(node) && kindOf(node) !== "hidden" && (HANDLED.has(node.type) || node.props.tabIndex >= 0);

function shut(node, value) {
  const { own } = node;
  if (!own.open) return;
  if (value !== undefined) own.said = `${value}`;
  Object.assign(own, { open: false, modal: false });
  view.layers = view.layers.filter((held) => held !== node);
  view.stale = true;
  if (own.back?.order >= 0) ask(own.back, "focus", true);
  own.back = null;
  view.queue.push(() => emit("onClose", node));
}

function dismiss(node) {
  const top = isDialog(node) ? node : view.layers.at(-1);
  if (top?.own.open && !emit("onCancel", top).defaultPrevented) shut(top);
}
