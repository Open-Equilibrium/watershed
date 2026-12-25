function dressControls(root) {
  for (const control of root.querySelectorAll('select:not([multiple]):not([data-own]), input:is([type="checkbox"], [type="radio"]):not([data-seen])')) {
    const style = getComputedStyle(control);
    if (control.localName === "input") {
      control.dataset.seen = "";
      if (style.position !== "absolute") continue;
      control.style.position = "static";
      const pinned = (one, two) => style[one] !== "auto" && style[two] !== "auto";
      const [wide, high] = [pinned("left", "right"), pinned("top", "bottom")];
      control.style.position = "";
      if ((wide || high) && style.opacity === "0") control.style.appearance = "none";
      if (wide && style.width === "13px" && control.style.width === "") control.style.width = "stretch";
      if (high && style.height === "13px" && control.style.height === "") control.style.height = "stretch";
    } else if (style.appearance !== "none" && !(control.size > 1)) {
      control.dataset.own = "";
      const [start, end, top, bottom] = [style.paddingInlineStart, style.paddingInlineEnd, style.paddingTop, style.paddingBottom].map(parseFloat);
      control.style.paddingInline = `${start + 4}px ${end + 11.5}px`;
      control.style.paddingBlock = `${top + 1}px ${bottom + 1}px`;
    }
  }
}
