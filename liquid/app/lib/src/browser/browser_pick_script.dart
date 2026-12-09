const pickScript = r'''(function (palette) {
  if (window.__liquidPick) window.__liquidPick();
  var MAX_ELEMENTS = 50;
  var HTML_MAX = 500;
  var active = true;
  var queued = false;
  var selected = [];
  var host = document.createElement('div');
  host.popover = 'manual';
  host.style.cssText = 'position:fixed;inset:0;width:auto;height:auto;margin:0;border:0;padding:0;overflow:visible;background:transparent;pointer-events:none;z-index:2147483646';
  host.style.zoom = String(1 / (parseFloat(getComputedStyle(document.documentElement).zoom) || 1));
  var shadow = host.attachShadow({ mode: 'closed' });
  var fill = 'color-mix(in srgb, ' + palette.accent + ' 10%, transparent)';
  var hover = box(palette.accent, fill);
  shadow.append(hover);

  function box(color, background) {
    var node = document.createElement('div');
    node.style.cssText = 'position:fixed;display:none;box-sizing:border-box;pointer-events:none;border:2px solid ' + color + ';background:' + background + ';border-radius:3px';
    return node;
  }
  function label() {
    var node = document.createElement('div');
    node.style.cssText = 'position:fixed;display:none;max-width:280px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;pointer-events:none;padding:2px 8px;border-radius:6px;font:600 12px system-ui,sans-serif;background:' + palette.accent + ';color:' + palette.onAccent;
    return node;
  }
  function place(node, rect) {
    node.style.left = rect.left + 'px';
    node.style.top = rect.top + 'px';
    node.style.width = rect.width + 'px';
    node.style.height = rect.height + 'px';
    node.style.display = 'block';
  }
  function visibleRect(element) {
    var rect = element.getBoundingClientRect();
    var left = Math.max(0, rect.left);
    var top = Math.max(0, rect.top);
    var right = Math.min(document.documentElement.clientWidth, rect.right);
    var bottom = Math.min(document.documentElement.clientHeight, rect.bottom);
    if (getComputedStyle(element).position !== 'fixed') {
      for (var ancestor = element.parentElement; ancestor; ancestor = ancestor.parentElement) {
        if (ancestor === document.body || ancestor === document.documentElement) break;
        var style = getComputedStyle(ancestor);
        var bounds = ancestor.getBoundingClientRect();
        var clipLeft = bounds.left + ancestor.clientLeft;
        var clipTop = bounds.top + ancestor.clientTop;
        if (style.overflowX !== 'visible') {
          left = Math.max(left, clipLeft);
          right = Math.min(right, clipLeft + ancestor.clientWidth);
        }
        if (style.overflowY !== 'visible') {
          top = Math.max(top, clipTop);
          bottom = Math.min(bottom, clipTop + ancestor.clientHeight);
        }
      }
    }
    return { left: left, top: top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
  }
  function describe(element) {
    var id = element.id ? '#' + element.id : '';
    var classes = typeof element.className === 'string' ? element.className.trim().split(/\s+/).filter(Boolean).slice(0, 2).map(function (name) { return '.' + name; }).join('') : '';
    return element.tagName.toLowerCase() + id + classes;
  }
  var STYLE_NAMES = ['display', 'position', 'width', 'height', 'margin', 'padding', 'color', 'background-color', 'font-family', 'font-size', 'font-weight', 'line-height', 'border', 'border-radius', 'opacity', 'flex-direction', 'gap', 'justify-content', 'align-items', 'z-index'];
  function unique(selector) {
    try { return document.querySelectorAll(selector).length === 1; } catch (error) { return false; }
  }
  function selectorOf(element) {
    if (element.id && unique('#' + CSS.escape(element.id))) return '#' + CSS.escape(element.id);
    var parts = [];
    var node = element;
    while (node && node.nodeType === 1 && node !== document.documentElement) {
      var part = node.tagName.toLowerCase();
      var parent = node.parentElement;
      if (parent) {
        var same = Array.prototype.filter.call(parent.children, function (child) { return child.tagName === node.tagName; });
        if (same.length > 1) part += ':nth-of-type(' + (same.indexOf(node) + 1) + ')';
      }
      parts.unshift(part);
      var selector = parts.join(' > ');
      if (unique(selector)) return selector.slice(0, 2048);
      node = parent;
    }
    return parts.join(' > ').slice(0, 2048) || null;
  }
  function stylesOf(element) {
    var computed = getComputedStyle(element);
    return STYLE_NAMES.map(function (name) { return name + ': ' + computed.getPropertyValue(name) + ';'; }).join('\n').slice(0, 4000);
  }
  function preview(html) {
    var cut = HTML_MAX;
    var before = html.charCodeAt(cut - 1);
    var after = html.charCodeAt(cut);
    if (before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff) cut -= 1;
    return html.slice(0, cut);
  }
  function post(message) {
    if (window.LiquidPick) window.LiquidPick.postMessage(JSON.stringify(message));
  }
  function report() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(function () {
      queued = false;
      if (!active) return;
      post({
        type: 'selection',
        pageTitle: document.title.trim() || null,
        elements: selected.map(function (item) {
          var r = item.element.getBoundingClientRect();
          return { tagName: item.element.tagName.toLowerCase(), htmlPreview: preview(item.element.outerHTML), selector: selectorOf(item.element), styles: stylesOf(item.element), rect: { x: r.left, y: r.top, width: r.width, height: r.height } };
        })
      });
    });
  }
  function refresh() {
    selected = selected.filter(function (item) {
      if (item.element.isConnected) return true;
      item.outline.remove();
      item.label.remove();
      return false;
    });
    selected.forEach(function (item) {
      var r = visibleRect(item.element);
      if (r.width <= 0 || r.height <= 0) {
        item.outline.style.display = 'none';
        item.label.style.display = 'none';
        return;
      }
      place(item.outline, r);
      item.label.textContent = describe(item.element);
      item.label.style.left = Math.max(4, r.left) + 'px';
      item.label.style.top = Math.max(4, r.top - 22) + 'px';
      item.label.style.display = 'block';
    });
    report();
  }
  function indexOf(element) {
    for (var i = 0; i < selected.length; i++) if (selected[i].element === element) return i;
    return -1;
  }
  function drop(index) {
    var item = selected.splice(index, 1)[0];
    item.outline.remove();
    item.label.remove();
  }
  function select(element, additive) {
    var index = indexOf(element);
    if (index >= 0) {
      drop(index);
    } else {
      if (!additive) while (selected.length) drop(0);
      if (selected.length < MAX_ELEMENTS) {
        var item = { element: element, outline: box(palette.accent, fill), label: label() };
        shadow.append(item.outline, item.label);
        selected.push(item);
      }
    }
    refresh();
  }
  function pickIn(scope, x, y) {
    var list = scope.elementsFromPoint(x, y);
    for (var i = 0; i < list.length; i++) {
      var element = list[i];
      if (!scope.contains(element) || element === host || element === document.documentElement || element === document.body) continue;
      return (element.shadowRoot && pickIn(element.shadowRoot, x, y)) || element;
    }
    return null;
  }
  function teardown() {
    if (!active) return;
    active = false;
    listeners.forEach(function (entry) { entry[0].removeEventListener(entry[1], entry[2], entry[3]); });
    host.remove();
    window.__liquidPick = null;
  }
  function onMove(event) {
    var element = event.target === host ? null : pickIn(document, event.clientX, event.clientY);
    if (element) place(hover, visibleRect(element));
    else hover.style.display = 'none';
  }
  function onDown(event) {
    if (event.button !== 0 || event.target === host) return;
    event.preventDefault();
    event.stopPropagation();
    var element = pickIn(document, event.clientX, event.clientY);
    if (element) select(element, event.shiftKey);
  }
  function onClick(event) {
    if (event.target === host) return;
    event.preventDefault();
    event.stopPropagation();
  }
  function onLeave(event) {
    if (event.relatedTarget === null) hover.style.display = 'none';
  }
  function onKey(event) {
    if (event.key !== 'Escape' || event.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    teardown();
    post({ type: 'cancel' });
  }

  var listeners = [
    [window, 'pointermove', onMove, true],
    [window, 'pointerdown', onDown, true],
    [window, 'click', onClick, true],
    [window, 'pointerout', onLeave, true],
    [window, 'keydown', onKey, true],
    [window, 'scroll', refresh, true],
    [window, 'resize', refresh, false]
  ];
  document.documentElement.appendChild(host);
  listeners.forEach(function (entry) { entry[0].addEventListener(entry[1], entry[2], entry[3]); });
  if (host.showPopover) host.showPopover();
  window.__liquidPick = teardown;
})''';

const stopPickScript = 'window.__liquidPick && window.__liquidPick()';
