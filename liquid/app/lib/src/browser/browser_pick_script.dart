import 'dart:convert';

import 'browser_pick.dart';

const pickScript = r'''(function (palette) {
  if (window.__liquidPick) window.__liquidPick();
  var MAX_ELEMENTS = 50;
  var MAX_MARQUEE_ELEMENTS = 20;
  var MAX_MARKS = 100;
  var MAX_STYLE_CHANGES = 200;
  var HTML_MAX = 500;
  var SVG = 'http://www.w3.org/2000/svg';
  var active = true;
  var queued = false;
  var selected = [];
  var regions = [];
  var strokes = [];
  var tool = 'select';
  var dragStart = null;
  var drawing = null;
  var host = document.createElement('div');
  host.popover = 'manual';
  host.style.cssText = 'position:fixed;inset:0;width:auto;height:auto;margin:0;border:0;padding:0;overflow:visible;background:transparent;pointer-events:none;z-index:2147483646';
  host.style.zoom = String(1 / (parseFloat(getComputedStyle(document.documentElement).zoom) || 1));
  var shadow = host.attachShadow({ mode: 'closed' });
  var fill = 'color-mix(in srgb, ' + palette.accent + ' 10%, transparent)';
  var hover = box(palette.accent, fill);
  var marquee = box(palette.accent, fill);
  var svg = document.createElementNS(SVG, 'svg');
  svg.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;overflow:visible;pointer-events:none';
  shadow.append(hover, marquee, svg);
  var cursor = new CSSStyleSheet();
  cursor.replaceSync('html[data-liquid-annotation-tool] body, html[data-liquid-annotation-tool] body * { cursor: crosshair !important; }');
  document.adoptedStyleSheets = document.adoptedStyleSheets.concat([cursor]);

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
  var EDITABLE = ['font-family', 'font-size', 'font-weight', 'line-height', 'color', 'background-color', 'opacity', 'border-radius', 'border-color', 'border-style', 'border-width', 'width', 'height', 'padding', 'margin', 'gap'];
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
    webkit.messageHandlers.pick.postMessage(JSON.stringify(message));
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
        tool: tool,
        elements: selected.map(function (item) {
          var r = item.element.getBoundingClientRect();
          return { tagName: item.element.tagName.toLowerCase(), htmlPreview: preview(item.element.outerHTML), selector: selectorOf(item.element), styles: stylesOf(item.element), rect: { x: r.left, y: r.top, width: r.width, height: r.height } };
        }),
        regions: regions.map(function (region) { return region.rect; }),
        styleChanges: selected.reduce(function (changes, item, index) {
          return changes.concat(Object.keys(item.changes).map(function (property) {
            return { element: index, property: property, previousValue: item.changes[property].previousValue, value: item.changes[property].value };
          }));
        }, []),
        style: selected.length ? panelStyle(selected[0].element) : null,
        strokes: strokes.map(function (stroke) { return stroke.bounds; })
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
  function panelStyle(element) {
    var computed = getComputedStyle(element);
    var style = {};
    EDITABLE.forEach(function (name) { style[name] = computed.getPropertyValue(name).slice(0, 4000); });
    return style;
  }
  function restore(item) {
    Object.keys(item.baseline).forEach(function (property) {
      if (item.baseline[property]) item.element.style.setProperty(property, item.baseline[property]);
      else item.element.style.removeProperty(property);
    });
  }
  function setStyle(property, value) {
    if (EDITABLE.indexOf(property) < 0 || typeof value !== 'string' || value.length > 200) return;
    var total = selected.reduce(function (sum, item) { return sum + Object.keys(item.changes).length + (property in item.changes ? 0 : 1); }, 0);
    if (total > MAX_STYLE_CHANGES) return;
    selected.forEach(function (item) {
      if (!(property in item.baseline)) item.baseline[property] = item.element.style.getPropertyValue(property);
      var previous = item.changes[property] ? item.changes[property].previousValue : getComputedStyle(item.element).getPropertyValue(property).trim();
      item.element.style.setProperty(property, value, 'important');
      item.changes[property] = { previousValue: previous.slice(0, 4000), value: value };
    });
    refresh();
  }
  function drop(index) {
    var item = selected.splice(index, 1)[0];
    restore(item);
    item.outline.remove();
    item.label.remove();
  }
  function add(element) {
    if (indexOf(element) >= 0 || selected.length >= MAX_ELEMENTS) return;
    var item = { element: element, outline: box(palette.accent, fill), label: label(), baseline: {}, changes: {} };
    shadow.append(item.outline, item.label);
    selected.push(item);
  }
  function select(element, additive) {
    var index = indexOf(element);
    if (index >= 0) {
      drop(index);
    } else {
      if (!additive) while (selected.length) drop(0);
      add(element);
    }
    refresh();
  }
  function rectOf(x1, y1, x2, y2) {
    return { x: Math.min(x1, x2), y: Math.min(y1, y2), width: Math.abs(x2 - x1), height: Math.abs(y2 - y1) };
  }
  function inside(rect, x, y) {
    return x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height;
  }
  function selectIn(rect) {
    var found = Array.prototype.map.call(document.querySelectorAll('body *'), function (element) {
      return { element: element, rect: element.getBoundingClientRect() };
    }).filter(function (candidate) {
      var r = candidate.rect;
      var element = candidate.element;
      if (r.width < 2 || r.height < 2) return false;
      if (!inside(rect, r.left + r.width / 2, r.top + r.height / 2)) return false;
      return element.children.length === 0 || element instanceof HTMLButtonElement || element instanceof HTMLAnchorElement || element.getAttribute('role') === 'button';
    }).sort(function (a, b) {
      return a.rect.width * a.rect.height - b.rect.width * b.rect.height;
    }).slice(0, MAX_MARQUEE_ELEMENTS);
    found.forEach(function (candidate) { add(candidate.element); });
    return found.length;
  }
  function mark(rect) {
    if (regions.length >= MAX_MARKS) return;
    var node = box(palette.accent, 'color-mix(in srgb, ' + palette.accent + ' 6%, transparent)');
    place(node, { left: rect.x, top: rect.y, width: rect.width, height: rect.height });
    shadow.append(node);
    regions.push({ rect: rect, node: node });
  }
  function startStroke(x, y) {
    var path = document.createElementNS(SVG, 'path');
    path.setAttribute('fill', 'none');
    path.setAttribute('stroke', palette.accent);
    path.setAttribute('stroke-width', '4');
    path.setAttribute('stroke-linecap', 'round');
    path.setAttribute('stroke-linejoin', 'round');
    svg.append(path);
    drawing = { points: [{ x: x, y: y }], d: 'M ' + x + ' ' + y, path: path, minX: x, minY: y, maxX: x, maxY: y };
  }
  function extendStroke(x, y) {
    var previous = drawing.points[drawing.points.length - 1];
    if (drawing.points.length > 1) drawing.d += ' Q ' + previous.x + ' ' + previous.y + ' ' + (previous.x + x) / 2 + ' ' + (previous.y + y) / 2;
    drawing.points.push({ x: x, y: y });
    drawing.minX = Math.min(drawing.minX, x);
    drawing.minY = Math.min(drawing.minY, y);
    drawing.maxX = Math.max(drawing.maxX, x);
    drawing.maxY = Math.max(drawing.maxY, y);
    drawing.path.setAttribute('d', drawing.d + ' L ' + x + ' ' + y);
  }
  function endStroke() {
    if (drawing.points.length > 1 && strokes.length < MAX_MARKS) {
      var pad = 7;
      strokes.push({ path: drawing.path, bounds: { x: drawing.minX - pad, y: drawing.minY - pad, width: drawing.maxX - drawing.minX + pad * 2, height: drawing.maxY - drawing.minY + pad * 2 } });
    } else {
      drawing.path.remove();
    }
    drawing = null;
  }
  function eraseAt(x, y) {
    for (var i = selected.length - 1; i >= 0; i--) {
      var r = selected[i].element.getBoundingClientRect();
      if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return drop(i);
    }
    for (var j = 0; j < regions.length; j++) {
      if (inside(regions[j].rect, x, y)) return regions.splice(j, 1)[0].node.remove();
    }
    for (var k = 0; k < strokes.length; k++) {
      if (inside(strokes[k].bounds, x, y)) return strokes.splice(k, 1)[0].path.remove();
    }
  }
  function useTool(next) {
    if (['select', 'marquee', 'draw', 'erase'].indexOf(next) < 0) return;
    tool = next;
    if (tool !== 'select') hover.style.display = 'none';
    if (tool !== 'marquee') marquee.style.display = 'none';
    document.documentElement.setAttribute('data-liquid-annotation-tool', tool);
    report();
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
    selected.forEach(restore);
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter(function (sheet) { return sheet !== cursor; });
    document.documentElement.removeAttribute('data-liquid-annotation-tool');
    window.__liquidPick = null;
    window.__liquidPickTool = null;
    window.__liquidPickStyle = null;
  }
  function onMove(event) {
    if (tool === 'marquee' && dragStart) {
      var r = rectOf(dragStart.x, dragStart.y, event.clientX, event.clientY);
      place(marquee, { left: r.x, top: r.y, width: r.width, height: r.height });
      return;
    }
    if (tool === 'draw' && drawing) {
      extendStroke(event.clientX, event.clientY);
      return;
    }
    if (tool !== 'select') return;
    var element = event.target === host ? null : pickIn(document, event.clientX, event.clientY);
    if (element) place(hover, visibleRect(element));
    else hover.style.display = 'none';
  }
  function onDown(event) {
    if (event.button !== 0 || event.target === host) return;
    event.preventDefault();
    event.stopPropagation();
    if (tool === 'select') {
      var element = pickIn(document, event.clientX, event.clientY);
      if (element) select(element, event.shiftKey);
      return;
    }
    if (tool === 'erase') {
      eraseAt(event.clientX, event.clientY);
      refresh();
      return;
    }
    dragStart = { x: event.clientX, y: event.clientY };
    if (tool === 'draw') startStroke(event.clientX, event.clientY);
  }
  function onUp(event) {
    if (!dragStart) return;
    event.preventDefault();
    event.stopPropagation();
    if (tool === 'marquee') {
      var r = rectOf(dragStart.x, dragStart.y, event.clientX, event.clientY);
      marquee.style.display = 'none';
      if (r.width >= 3 && r.height >= 3 && selectIn(r) === 0) mark(r);
    } else if (drawing) {
      endStroke();
    }
    dragStart = null;
    refresh();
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
    if (event.isComposing || event.metaKey || event.ctrlKey || event.altKey) return;
    var next = { v: 'select', r: 'marquee', d: 'draw', e: 'erase' }[event.key];
    if (next) return useTool(next);
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    teardown();
    post({ type: 'cancel' });
  }

  function fromPerson(hear) {
    return function (event) { if (event.isTrusted) hear(event); };
  }

  var listeners = [
    [window, 'pointermove', fromPerson(onMove), true],
    [window, 'pointerdown', fromPerson(onDown), true],
    [window, 'pointerup', fromPerson(onUp), true],
    [window, 'pointercancel', fromPerson(onUp), true],
    [window, 'click', fromPerson(onClick), true],
    [window, 'pointerout', fromPerson(onLeave), true],
    [window, 'keydown', fromPerson(onKey), true],
    [window, 'scroll', refresh, true],
    [window, 'resize', refresh, false]
  ];
  document.documentElement.appendChild(host);
  listeners.forEach(function (entry) { entry[0].addEventListener(entry[1], entry[2], entry[3]); });
  if (host.showPopover) host.showPopover();
  document.documentElement.setAttribute('data-liquid-annotation-tool', tool);
  window.__liquidPick = teardown;
  window.__liquidPickTool = useTool;
  window.__liquidPickStyle = setStyle;
})''';

const stopPickScript = 'window.__liquidPick && window.__liquidPick()';

String pickStyleScript(String property, String value) =>
    'window.__liquidPickStyle && window.__liquidPickStyle(${jsonEncode(property)}, ${jsonEncode(value)})';

String pickToolScript(BrowserPickTool tool) =>
    'window.__liquidPickTool && window.__liquidPickTool(${jsonEncode(tool.name)})';
