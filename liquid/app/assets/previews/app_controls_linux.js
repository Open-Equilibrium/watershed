const filled = (style, one, two, ...margins) => CSS.supports("width", "stretch") ? "stretch" : `calc(100% - ${[style[one], style[two], ...margins].join(" - ")})`;
function dressControls(root) {
  mendSheets();
  for (const field of root.querySelectorAll('input[type="week"]')) {
    const value = field.value;
    field.type = "text";
    field.dataset.isoWeek = "";
    field.placeholder ||= "YYYY-Www";
    field.style.minWidth = "12ch";
    field.value = value;
    let last = value;
    field.addEventListener("focus", () => { last = field.value; });
    field.addEventListener("input", event => {
      if (!field.value || /^[0-9]{4,}-W[0-9]{2}$/.test(field.value)) last = field.value;
      else event.stopPropagation();
    });
    field.addEventListener("blur", () => { field.value = last; });
  }
  for (const field of root.querySelectorAll('input[type="range"]')) {
    const style = getComputedStyle(field);
    if (!style.writingMode.startsWith("vertical") || style.appearance === "none" && field.dataset.vertical === undefined) continue;
    if (field.dataset.vertical === undefined) {
      field.dataset.vertical = "";
      field.style.appearance = "none";
      field.style.backgroundSize = "5px 100%";
      field.style.backgroundRepeat = "no-repeat";
      field.style.backgroundPosition = "center";
      field.addEventListener("input", paintRail);
    }
    paintRail.call(field);
  }
  for (const control of root.querySelectorAll('select:not([multiple]):not([data-own]), input:is([type="checkbox"], [type="radio"]):not([data-seen])')) {
    const style = getComputedStyle(control);
    if (control.localName === "input") {
      control.dataset.seen = "";
      if (`${control.computedStyleMap?.().get("width")}`.endsWith("%") && /^auto$|%$/.test(style.minWidth)) control.style.minWidth = "13px";
      if (style.position !== "absolute") continue;
      control.style.position = "static";
      const small = name => `${control.computedStyleMap?.().get(name) ?? style[name]}` === "13px";
      const pinned = (one, two) => style[one] !== "auto" && style[two] !== "auto";
      const [wide, high] = [pinned("left", "right"), pinned("top", "bottom")];
      control.style.position = "";
      if ((wide || high) && style.opacity === "0") control.style.appearance = "none";
      if (wide && small("width") && control.style.width === "") control.style.width = filled(style, "left", "right", style.marginLeft, style.marginRight);
      if (high && small("height") && control.style.height === "") control.style.height = filled(style, "top", "bottom", style.marginTop, style.marginBottom);
    } else if (style.appearance !== "none" && !(control.size > 1)) {
      control.dataset.own = "";
      const [start, end, top, bottom] = [style.paddingInlineStart, style.paddingInlineEnd, style.paddingTop, style.paddingBottom].map(parseFloat);
      control.style.paddingInline = `${start + 4}px ${end + 11.5}px`;
      control.style.paddingBlock = `${top + 1}px ${bottom + 1}px`;
    }
  }
}

function paintRail() {
  const low = Number(this.min || 0);
  const fraction = (this.valueAsNumber - low) / (Number(this.max || 100) - low);
  const side = getComputedStyle(this).direction === "rtl" ? "top" : "bottom";
  this.style.backgroundImage = `linear-gradient(to ${side}, #146ad4 ${fraction*100}%, #acb6c1 0%)`;
}
