import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_decor.dart';
import 'css_layout.dart';
import 'css_motion.dart';
import 'css_style.dart';
import 'css_svg.dart';
import 'css_value.dart';

typedef _Clip = (Box, Offset);

final class _Live {
  _Live(this.box, this.at, this.clips);

  final Box box;
  final Offset at;
  final List<_Clip> clips;
}

final class _Recorder {
  final entries = <Object>[];
  final clips = <_Clip>[];
  ui.PictureRecorder? _open;
  Canvas? _canvas;

  Canvas get canvas {
    if (_canvas case final canvas?) return canvas;
    final canvas = _canvas = Canvas(_open = ui.PictureRecorder());
    for (final (box, at) in clips) {
      canvas
        ..save()
        ..clipRRect(innerShape(box, at));
    }
    return canvas;
  }

  void push(Box box, Offset at) {
    clips.add((box, at));
    _canvas
      ?..save()
      ..clipRRect(innerShape(box, at));
  }

  void pop() {
    clips.removeLast();
    _canvas?.restore();
  }

  void cut() {
    if (_open case final open?) {
      entries.add(open.endRecording());
      _open = null;
      _canvas = null;
    }
  }
}

final class Scene extends ChangeNotifier implements LayoutHost {
  Scene({required this.fonts, required this.images});

  CssFonts fonts;
  ImageSource images;
  Size Function(Box box, double width)? measureWidget;

  Box? root;
  BoxLayout? _layout;
  double now = 0;
  bool still = false;
  List<Box> movers = [];
  List<Box> canvases = [];
  List<Box> widgetBoxes = [];
  bool relayout = true;
  final _interned = <String, CssStyle>{};

  bool get heavy => root?.heavy ?? false;

  bool get moving => movers.any((box) => box.motion!.running);

  List<CssStyle> _styles(List<Object?> table, String Function(Json) key) => [
    for (final raw in table)
      _interned[key(raw! as Json)] ??= CssStyle(raw as Json),
  ];

  void update(Json tree, String Function(Json) key) {
    final css = tree['css']! as Json;
    if (_interned.length > 4000) _interned.clear();
    final old = root;
    final next = BoxBuilder(_styles(css['styles']! as List, key)).root(tree);
    if (old != null) _adopt(old, next);
    root = next;
    movers = [];
    canvases = [];
    widgetBoxes = [];
    for (final box in next.all) {
      final style = box.base;
      final moves =
          style.list('animation-name').isNotEmpty ||
          style.list('transition-property').isNotEmpty;
      if (moves) {
        final motion = box.motion ??= Motion();
        movers.add(box);
        box.style = motion.sample(style, now, still: still);
      } else {
        box
          ..motion = null
          ..style = style;
      }
      if (box.canvas != null) canvases.add(box);
      if (box.kit != null || widgets.contains(box.tag)) widgetBoxes.add(box);
    }
    _arrange(next);
    if (old == null || !_sameLayout(old, next)) {
      _layout = null;
      relayout = true;
    }
    notifyListeners();
  }

  void _adopt(Box old, Box next) {
    next
      ..scroll = old.scroll
      ..motion = old.motion
      ..drawing = old.drawing
      ..child = old.child;
    if (next.shape && same(old.props, next.props)) {
      next.shapeCache = old.shapeCache;
    }
    if (old.motion == null &&
        next.base.list('transition-property').isNotEmpty) {
      next.motion = Motion();
    }
    next.motion?.retarget(old.base, next.base, now);
    _pair(old.children, next.children);
    if (old.inlines.isNotEmpty) _pair(old.inlines, next.inlines);
  }

  void _pair(List<Box> old, List<Box> next) {
    final known = <(String, Object?), Box>{};
    final counts = <String, int>{};
    (String, Object?) name(Box box) {
      if (box.props['key'] case final key?) return (box.tag, 'key $key');
      return (box.tag, counts.update(box.tag, (n) => n + 1, ifAbsent: () => 0));
    }

    for (final box in old) {
      known[name(box)] = box;
    }
    counts.clear();
    for (final box in next) {
      if (known[name(box)] case final match?) _adopt(match, box);
    }
  }

  bool _sameLayout(Box old, Box next) {
    final layout = _layout;
    if (layout == null) return false;
    final pairs = <(Box, Box)>[];
    bool walk(Box a, Box b) {
      if (a.tag != b.tag ||
          a.children.length != b.children.length ||
          a.isText != b.isText ||
          (a.kit == null) != (b.kit == null)) {
        return false;
      }
      pairs.add((a, b));
      if (a.shape) return true;
      for (var i = 0; i < a.children.length; i++) {
        if (!walk(a.children[i], b.children[i])) return false;
      }
      return true;
    }

    if (!walk(old, next)) return false;
    var changed = false;
    for (final (a, b) in pairs) {
      if (a.isText && !_sameText(a, b)) return false;
      if (a.kit != null && !same(a.kit, b.kit)) return false;
      if (!same(a.style.layout, b.style.layout) ||
          !same(a.props['width'], b.props['width']) ||
          !same(a.props['height'], b.props['height']) ||
          !same(a.props['src'], b.props['src'])) {
        changed = true;
      }
    }
    if (changed) return false;
    for (final (a, b) in pairs) {
      b
        ..size = a.size
        ..pos = a.pos
        ..content = a.content
        ..border = a.border
        ..padding = a.padding
        ..painter = a.painter
        ..node = a.node;
      if (a.layout case final layout?) {
        b.layout = layout;
        layout.boxes[a.node] = b;
      }
    }
    final renewed = Map<Box, Box>.identity()
      ..addEntries([for (final (a, b) in pairs) MapEntry(a, b)]);
    for (final (a, b) in pairs) {
      b.anchor = renewed[a.anchor];
    }
    return true;
  }

  bool _sameText(Box a, Box b) {
    final (old, next) = (a.pieces!, b.pieces!);
    if (old.length != next.length || !identical(a.base, b.base)) return false;
    for (var i = 0; i < old.length; i++) {
      if (old[i].text != next[i].text ||
          !identical(old[i].style, next[i].style)) {
        return false;
      }
    }
    return true;
  }

  void _arrange(Box top) {
    bool visit(Box box, Box owner, Box context) {
      final style = box.style;
      final layered =
          identical(box, top) ||
          !box.shape && !box.isText && (style.stacks || style.positioned);
      final stacks =
          identical(box, top) || !box.shape && !box.isText && style.stacks;
      box
        ..layered = layered
        ..owner = layered ? box : owner
        ..layers = []
        ..entries = null;
      for (final inline in box.inlines) {
        inline.owner = box.owner;
      }
      if (layered && !identical(box, top)) context.layers.add(box);
      var heavy =
          box.kit != null ||
          widgets.contains(box.tag) ||
          style.backdrop.isNotEmpty;
      for (final child in box.children) {
        heavy = visit(child, box.owner, stacks ? box : context) || heavy;
      }
      return box.heavy = heavy;
    }

    visit(top, top, top);
    void sort(Box box) {
      if (box.layers.length > 1) {
        final places = {
          for (final (index, layer) in box.layers.indexed) layer: index,
        };
        box.layers.sort((a, b) {
          final by = (a.style.z ?? 0).compareTo(b.style.z ?? 0);
          return by != 0 ? by : places[a]!.compareTo(places[b]!);
        });
      }
      box.children.forEach(sort);
    }

    sort(top);
  }

  void step(double time) {
    now = time;
    var arranged = false;
    for (final box in movers) {
      final before = box.style;
      final motion = box.motion!;
      final next = motion.sample(box.base, now, still: still);
      if (identical(before, next)) continue;
      box.style = next;
      if (before.stacks != next.stacks || before.z != next.z) arranged = true;
      final deep =
          motion.touched.isEmpty ||
          motion.touched.any((name) => !compositing.contains(name));
      if (deep || box.shape) box.owner.entries = null;
      if (deep && !box.shape && !same(before.layout, next.layout)) {
        box.layout?.restyle(box);
        _unsettle(box);
        relayout = true;
      }
      if (motion.touched.any(_inherits) ||
          deep && before.colour != next.colour) {
        _recolour(box, before, next);
      }
    }
    if (arranged) _arrange(root!);
    notifyListeners();
  }

  void _unsettle(Box box) {
    var line = box.layout?.root.anchor;
    while (line != null) {
      line.layout?.dirty(line);
      line = line.layout?.root.anchor;
    }
  }

  static bool _inherits(String name) => name == 'color' || name == 'fill';

  void _recolour(Box box, CssStyle before, CssStyle next) {
    for (final child in box.children) {
      if (!child.isText) continue;
      final pieces = child.pieces!;
      for (var i = 0; i < pieces.length; i++) {
        if (!pieces[i].atomic && pieces[i].box == null) {
          pieces[i] = (
            text: pieces[i].text,
            style: next,
            box: null,
            atomic: false,
          );
        }
      }
      child
        ..style = next
        ..painter = null
        ..inked = null;
      if (relayout) {
        child.layout?.dirty(child);
        _unsettle(child);
      } else {
        settle(child);
      }
    }
  }

  void forget() {
    for (final box in root?.all ?? const <Box>[]) {
      box
        ..painter = null
        ..inked = null
        ..layout = null
        ..entries = null;
    }
    _layout = null;
    relayout = true;
    notifyListeners();
  }

  void painted() => notifyListeners();

  Size layout(double width) {
    final top = root!;
    final engine = _layout ??= BoxLayout(top, this);
    final size = engine.compute(width, maxContent);
    relayout = false;
    for (final box in top.all) {
      box.entries = null;
    }
    return Size(width, size.height);
  }

  InlineSpan _span(Box box, {bool ink = false}) => TextSpan(
    children: [
      for (final piece in box.pieces!)
        if (piece.atomic)
          WidgetSpan(
            alignment: PlaceholderAlignment.baseline,
            baseline: TextBaseline.alphabetic,
            child: const SizedBox.shrink(),
          )
        else
          TextSpan(
            text: piece.text,
            style: (piece.box?.style ?? piece.style).text(
              fonts,
              ink: ink ? const Color(0xff000000) : null,
            ),
          ),
    ],
  );

  TextPainter painterOf(Box box, {bool ink = false}) {
    if (!ink) {
      if (box.painter case final painter?) return painter;
    }
    final style = box.style;
    final container = box.parent!.base;
    final clamp = container.map['line-clamp'];
    final ellipsis =
        container.str('text-overflow') == 'ellipsis' && style.nowrap;
    final align = switch (style.str('text-align', 'start')) {
      'right' || 'end' => TextAlign.right,
      'center' => TextAlign.center,
      'justify' => TextAlign.justify,
      _ => TextAlign.left,
    };
    final painter = TextPainter(
      text: _span(box, ink: ink),
      textDirection: TextDirection.ltr,
      textAlign: align,
      maxLines: clamp is num
          ? clamp.round()
          : ellipsis
          ? 1
          : null,
      ellipsis: clamp is num || ellipsis ? '…' : null,
      strutStyle: StrutStyle.fromTextStyle(
        style.text(fonts),
        forceStrutHeight: false,
      ),
    );
    if (ink) return painter;
    return box.painter = painter;
  }

  void _place(Box box, TextPainter painter, double width) {
    if (box.children.isEmpty) return;
    painter.setPlaceholderDimensions(
      box.holes = [
        for (final piece in box.pieces!)
          if (piece.atomic) _atomic(piece.box!, width, box.base),
      ],
    );
  }

  PlaceholderDimensions _atomic(Box box, double width, CssStyle around) {
    final layout = box.layout ??= BoxLayout(box, this);
    final shared = width >= 0 && box.style.map['width'] is List;
    var size = layout.compute(shared ? width : maxContent, maxContent);
    if (width >= 0 && size.width > width) {
      size = layout.compute(width, maxContent);
    }
    final margin = _margin(box, width);
    final full = margin.inflateSize(size);
    final rise = switch (box.style.str('vertical-align', 'baseline')) {
      'top' || 'text-top' => _ascent(around).$1,
      'middle' => full.height / 2 + around.fontSize * 0.25,
      'bottom' ||
      'text-bottom' => full.height - _ascent(around).$2 + _ascent(around).$1,
      final place =>
        margin.top +
            (_baseline(box) ?? size.height + margin.bottom) +
            switch (place) {
              'super' => around.fontSize * 0.33,
              'sub' => around.fontSize * -0.2,
              _ => 0,
            },
    };
    return PlaceholderDimensions(
      size: full,
      alignment: PlaceholderAlignment.baseline,
      baseline: TextBaseline.alphabetic,
      baselineOffset: rise,
    );
  }

  final _ascents = Expando<(double, double)>();

  (double, double) _ascent(CssStyle style) => _ascents[style] ??= () {
    final painter = TextPainter(
      text: TextSpan(text: 'x', style: style.text(fonts)),
      textDirection: TextDirection.ltr,
    )..layout();
    final base = painter.computeDistanceToActualBaseline(
      TextBaseline.alphabetic,
    );
    final made = (base, painter.height);
    painter.dispose();
    return made;
  }();

  EdgeInsets _margin(Box box, double width) {
    double side(String name) =>
        resolve(box.style.map['margin-$name'], math.max(0, width));
    return EdgeInsets.fromLTRB(
      side('left'),
      side('top'),
      side('right'),
      side('bottom'),
    );
  }

  double? _baseline(Box box) {
    if (box.isText) {
      return box.painter?.computeDistanceToActualBaseline(
        TextBaseline.alphabetic,
      );
    }
    if (box.tag == 'input' || box.tag == 'select') {
      return box.size.height / 2 + box.style.fontSize * 0.35;
    }
    if (box.clips && !box.tag.startsWith('button')) return null;
    for (final child in box.children) {
      if (child.style.position == 'absolute' || child.shape) continue;
      final inner = _baseline(child);
      if (inner != null) return child.pos.dy + inner;
    }
    return null;
  }

  @override
  Size? natural(Box box) {
    switch (box.tag) {
      case 'canvas':
        return Size(
          number(box.props['width'], 300),
          number(box.props['height'], 150),
        );
      case 'svg':
        final view = viewBoxOf(box);
        final width = box.props['width'];
        final height = box.props['height'];
        if (view == null) return Size(number(width, 300), number(height, 150));
        return view.size;
      case 'img':
        final inside = box.children.firstOrNull;
        if (inside != null) return natural(inside);
        final image = images('${box.props['src']}');
        return image == null
            ? null
            : Size(image.width.toDouble(), image.height.toDouble());
      default:
        return null;
    }
  }

  @override
  (double, double, double) measure(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
    double height,
  ) {
    if (!box.isText) return _measureOther(box, knownWidth, knownHeight, width);
    final painter = painterOf(box);
    if (box.children.isNotEmpty || painter.plainText.isEmpty) {
      _place(box, painter, width);
    }
    final most = math.max(0.0, width >= 0 ? width : double.infinity);
    double made;
    if (knownWidth >= 0) {
      made = knownWidth;
    } else {
      painter.layout();
      made = width == minContent
          ? (box.style.nowrap
                ? painter.maxIntrinsicWidth
                : painter.minIntrinsicWidth)
          : math.min(painter.maxIntrinsicWidth, most);
      made += 0.02;
    }
    painter.layout(
      maxWidth: box.style.nowrap && painter.ellipsis == null
          ? double.infinity
          : made,
    );
    return (
      made,
      knownHeight >= 0 ? knownHeight : painter.height,
      painter.computeDistanceToActualBaseline(TextBaseline.alphabetic),
    );
  }

  (double, double, double) _measureOther(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
  ) {
    if (box.kit != null || widgets.contains(box.tag)) {
      final room = knownWidth >= 0
          ? knownWidth
          : width >= 0
          ? width
          : box.tag == 'select'
          ? 120.0
          : 280.0;
      final size = measureWidget?.call(box, room) ?? Size(room, 24);
      return (
        knownWidth >= 0 ? knownWidth : size.width,
        knownHeight >= 0 ? knownHeight : size.height,
        -1,
      );
    }
    final own = natural(box) ?? Size.zero;
    final ratio = own.height > 0 ? own.width / own.height : 0.0;
    if (knownWidth >= 0) {
      final tall = ratio > 0 ? knownWidth / ratio : 0.0;
      return (knownWidth, knownHeight >= 0 ? knownHeight : tall, -1);
    }
    if (knownHeight >= 0) return (knownHeight * ratio, knownHeight, -1);
    if (box.tag == 'svg' && width >= 0 && box.props['width'] == null) {
      return (width, ratio > 0 ? width / ratio : 150, -1);
    }
    return (own.width, own.height, -1);
  }

  @override
  void settle(Box box) {
    final painter = painterOf(box);
    _place(box, painter, box.size.width);
    final wide = box.style.nowrap && painter.ellipsis == null;
    painter.layout(
      minWidth: box.size.width,
      maxWidth: wide ? double.infinity : box.size.width,
    );
    if (wide && painter.width > box.size.width + 0.5) {
      painter.layout(maxWidth: double.infinity);
    }
    box.content = painter.size;
    if (box.children.isEmpty) return;
    final places = painter.inlinePlaceholderBoxes ?? const [];
    for (final (index, child) in box.children.indexed) {
      if (index >= places.length) break;
      final margin = _margin(child, box.size.width);
      child
        ..anchor = box
        ..pos = places[index].toRect().topLeft + margin.topLeft;
    }
  }

  Matrix4? _matrix(Box box) {
    final parent = box.parent;
    final deep = parent?.style.perspective ?? 0;
    if (!box.style.transformed && deep <= 0) return null;
    final matrix = box.style.transform(box.size);
    if (deep > 0) {
      final origin = parent!.style.map['perspective-origin'] == null
          ? parent.size.center(Offset.zero)
          : positionOf(parent.style.map['perspective-origin'], parent.size);
      final at = origin - box.pos;
      matrix.leftMultiply(
        Matrix4.translationValues(at.dx, at.dy, 0)
          ..multiply(Matrix4.identity()..setEntry(3, 2, -1 / deep))
          ..translateByDouble(-at.dx, -at.dy, 0, 1),
      );
    }
    return matrix;
  }

  Matrix4 _deep(Box box) {
    final own = _matrix(box) ?? Matrix4.identity();
    final parent = box.parent;
    if (parent == null || !parent.style.preserves) return own;
    return _deep(parent)
      ..translateByDouble(box.pos.dx, box.pos.dy, 0, 1)
      ..multiply(own);
  }

  bool _turnedAway(Box box) {
    if (box.style.str('backface-visibility') != 'hidden') return false;
    final matrix = _deep(box);
    Offset at(double x, double y) =>
        MatrixUtils.transformPoint(matrix, Offset(x, y));
    final (a, b, c) = (at(0, 0), at(10, 0), at(0, 10));
    final (u, v) = (b - a, c - a);
    return u.dx * v.dy - u.dy * v.dx < 0;
  }

  void paint(PaintingContext context, Offset offset) {
    final top = root!;
    final grouped = top.layers.any((layer) => layer.style.blend != null);
    _group(context, offset, top, grouped);
  }

  void _group(PaintingContext context, Offset at, Box box, bool grouped) {
    if (!grouped || box.heavy) return _content(context, at, box);
    context.canvas.saveLayer(null, Paint());
    _content(context, at, box);
    context.canvas.restore();
  }

  void _context(PaintingContext context, Offset at, Box box) {
    final style = box.style;
    if (style.opacity <= 0 && !box.heavy || _turnedAway(box)) return;
    final matrix = _matrix(box);
    if (matrix == null) return _effects(context, at, box);
    if (matrix.determinant().abs() < 1e-9) return;
    context.pushTransform(
      box.heavy,
      at,
      matrix,
      (context, at) => _effects(context, at, box),
    );
  }

  void _effects(PaintingContext context, Offset at, Box box) {
    final style = box.style;
    void clipped(PaintingContext context, Offset at) {
      final path = clipPath(style.clip, at & box.size);
      if (path == null) return _filtered(context, at, box);
      context.pushClipPath(
        box.heavy,
        Offset.zero,
        path.getBounds(),
        path,
        (context, _) => _filtered(context, at, box),
      );
    }

    void masked(PaintingContext context, Offset at) {
      if (style.mask is! Map || box.heavy) return clipped(context, at);
      context.canvas.saveLayer(null, Paint());
      clipped(context, at);
      context.canvas
        ..drawRect(
          (at & box.size).inflate(0.5),
          Paint()
            ..blendMode = BlendMode.dstIn
            ..shader = gradient(style.mask! as Json, at & box.size),
        )
        ..restore();
    }

    if (style.opacity >= 1 && style.blend == null) return masked(context, at);
    if (box.heavy) {
      context.pushOpacity(at, (style.opacity * 255).round(), masked);
      return;
    }
    if (style.blend == null &&
        box.children.isEmpty &&
        box.drawing == null &&
        box.tag != 'img' &&
        paintsOf(style) == 1 &&
        style.list('box-shadow').isEmpty &&
        style.filters.isEmpty &&
        style.mask is! Map &&
        style.clip.isEmpty) {
      paintDecor(context.canvas, at, box, images, alpha: style.opacity);
      return;
    }
    context.canvas.saveLayer(
      null,
      Paint()
        ..color = Color.fromRGBO(0, 0, 0, style.opacity)
        ..blendMode = style.blend ?? BlendMode.srcOver,
    );
    masked(context, at);
    context.canvas.restore();
  }

  void _filtered(PaintingContext context, Offset at, Box box) {
    final filters = box.style.filters;
    if (filters.isEmpty) return _backed(context, at, box);
    final filter = imageFilter(filters);
    if (box.heavy) {
      if (filter == null) return _backed(context, at, box);
      context.pushLayer(
        ImageFilterLayer(imageFilter: filter),
        (context, at) => _backed(context, at, box),
        at,
      );
      return;
    }
    final canvas = context.canvas;
    for (final raw in filters) {
      if (raw case ['drop-shadow', num x, num y, num blur, final colour]) {
        canvas
          ..save()
          ..translate(x.toDouble(), y.toDouble())
          ..saveLayer(
            null,
            Paint()
              ..imageFilter = ui.ImageFilter.blur(
                sigmaX: blur / 1,
                sigmaY: blur / 1,
                tileMode: TileMode.decal,
              )
              ..colorFilter = ColorFilter.mode(
                colourOf(colour)!,
                BlendMode.srcIn,
              ),
          );
        _content(context, at, box);
        canvas
          ..restore()
          ..restore();
      }
    }
    if (filter == null) return _content(context, at, box);
    canvas.saveLayer(null, Paint()..imageFilter = filter);
    _content(context, at, box);
    canvas.restore();
  }

  void _backed(PaintingContext context, Offset at, Box box) {
    final filter = imageFilter(box.style.backdrop);
    if (filter == null) {
      final grouped = box.layers.any((layer) => layer.style.blend != null);
      return _group(
        context,
        at,
        box,
        grouped || box.style.str('isolation') == 'isolate' && grouped,
      );
    }
    final shape = box.style.shape(at & box.size);
    context.pushClipRRect(true, Offset.zero, shape.outerRect, shape, (
      context,
      _,
    ) {
      context.pushLayer(
        BackdropFilterLayer(filter: filter),
        (_, _) {},
        Offset.zero,
      );
    });
    _content(context, at, box);
  }

  void _content(PaintingContext context, Offset at, Box box) {
    final entries = box.entries ??= _record(box);
    final below = box.layers.takeWhile((layer) => (layer.style.z ?? 0) < 0);
    final split = entries.first as _Self;
    if (below.isNotEmpty) {
      _draw(context, at, split.entries);
      for (final layer in below) {
        _layer(context, at, box, layer);
      }
      _draw(context, at, entries.skip(1));
    } else {
      _draw(context, at, split.entries);
      _draw(context, at, entries.skip(1));
    }
    var above = box.layers.skipWhile((layer) => (layer.style.z ?? 0) < 0);
    if (box.style.preserves) {
      above = [...above]..sort((a, b) => _depth(a).compareTo(_depth(b)));
    }
    for (final layer in above) {
      _layer(context, at, box, layer);
    }
    if (box.clips) _bars(context.canvas, at, box);
  }

  double _depth(Box box) {
    final matrix = _matrix(box) ?? Matrix4.identity();
    final (x, y) = (box.size.width / 2, box.size.height / 2);
    return matrix.entry(2, 0) * x + matrix.entry(2, 1) * y + matrix.entry(2, 3);
  }

  void _draw(PaintingContext context, Offset at, Iterable<Object> entries) {
    for (final entry in entries) {
      if (entry is ui.Picture) {
        context.canvas
          ..save()
          ..translate(at.dx, at.dy)
          ..drawPicture(entry)
          ..restore();
      } else if (entry is _Live) {
        _clipped(context, at, entry.clips, entry.box.heavy, (context) {
          _live(context, at + entry.at, entry.box);
        });
      }
    }
  }

  void _clipped(
    PaintingContext context,
    Offset at,
    List<_Clip> clips,
    bool heavy,
    void Function(PaintingContext context) paint,
  ) {
    if (clips.isEmpty) return paint(context);
    final (box, place) = clips.first;
    final shape = innerShape(box, at + place);
    context.pushClipRRect(
      heavy,
      Offset.zero,
      shape.outerRect,
      shape,
      (context, _) => _clipped(context, at, clips.sublist(1), heavy, paint),
    );
  }

  void _layer(PaintingContext context, Offset at, Box owner, Box layer) {
    final clips = <_Clip>[];
    final start = owner.global;
    for (var up = layer.anchor; up != null; up = up.anchor) {
      if (up.clips && up.within(owner)) {
        clips.insert(0, (up, up.global - start));
      }
      if (identical(up, owner)) break;
    }
    final place = layer.global - start + _stuck(layer);
    _clipped(
      context,
      at,
      clips,
      layer.heavy,
      (context) => layer.style.stacks
          ? _context(context, at + place, layer)
          : _content(context, at + place, layer),
    );
  }

  Offset _stuck(Box box) {
    if (box.style.position != 'sticky') return Offset.zero;
    var up = box.anchor;
    while (up != null && !up.clips) {
      up = up.anchor;
    }
    final frame = up;
    final parent = box.parent;
    if (frame == null || parent == null) return Offset.zero;
    final top = box.style.map['top'];
    if (top == null || top == 'auto') return Offset.zero;
    final at = box.global.dy - frame.global.dy - frame.border.top;
    final wanted = resolve(top, frame.inner.height) - at;
    final room =
        parent.size.height -
        (box.global.dy - parent.global.dy) -
        box.size.height;
    return Offset(0, wanted.clamp(0, math.max(0, room)));
  }

  List<Object> _record(Box box) {
    final self = _Recorder();
    _self(self, Offset.zero, box);
    self.cut();
    final flow = _Recorder();
    _inside(flow, Offset.zero, box);
    flow.cut();
    return [_Self(self.entries), ...flow.entries];
  }

  bool _separate(Box box) =>
      box.kit != null ||
      widgets.contains(box.tag) ||
      box.canvas != null ||
      box.motion != null &&
          (box.motion!.running || box.motion!.touched.isNotEmpty) &&
          !box.layered ||
      box.tag == 'svg' && box.all.any((shape) => shape.motion != null);

  void _self(_Recorder recorder, Offset at, Box box) {
    if (!box.style.visible) return;
    if (_separate(box)) {
      recorder
        ..cut()
        ..entries.add(_Live(box, at, [...recorder.clips]));
      return;
    }
    _ink(recorder.canvas, at, box);
  }

  void _live(PaintingContext context, Offset at, Box box) {
    if (widgets.contains(box.tag) || box.kit != null) {
      paintDecor(context.canvas, at, box, images);
      if (box.child case final child?) {
        context.paintChild(child, at + box.contentRect.topLeft);
      }
      return;
    }
    _ink(context.canvas, at, box);
  }

  void _ink(Canvas canvas, Offset at, Box box) {
    if (box.isText) {
      if (box.painter case final painter?) {
        paintLines(canvas, at, box, painter, over: false);
        painter.paint(canvas, at);
        paintLines(canvas, at, box, painter, over: true);
      }
      return;
    }
    if (paintsOf(box.style) > 0) paintDecor(canvas, at, box, images);
    if (box.style.clipsText) _inkedBackground(canvas, at, box);
    final space = box.contentRect.shift(at);
    switch (box.tag) {
      case 'svg':
        SvgPainter(box, fonts).paint(canvas, space);
      case 'img':
        _image(canvas, space, at, box);
      case 'canvas':
        if (box.drawing case (final picture, final isolated)) {
          canvas
            ..save()
            ..clipRRect(innerShape(box, at))
            ..translate(space.left, space.top);
          if (isolated) canvas.saveLayer(null, Paint());
          canvas.drawPicture(picture);
          if (isolated) canvas.restore();
          canvas.restore();
        }
      case 'progress' || 'meter':
        final most = number(box.props['max'], 1);
        final share = (number(box.props['value']) / most).clamp(0.0, 1.0);
        final accent = colourOf(box.style.map['accent-color']);
        canvas
          ..save()
          ..clipRRect(innerShape(box, at))
          ..drawRect(
            space.topLeft & Size(space.width * share, space.height),
            Paint()..color = accent ?? box.style.colour,
          )
          ..restore();
    }
    if (box.style.display == 'list-item') _marker(canvas, at, box);
  }

  void _image(Canvas canvas, Rect space, Offset at, Box box) {
    final fit = box.style.str('object-fit', 'fill');
    canvas
      ..save()
      ..clipRRect(innerShape(box, at));
    if (box.children.firstOrNull case final drawing?) {
      final size = natural(drawing) ?? space.size;
      final placed = _fitted(space, size, fit, box);
      SvgPainter(drawing, fonts).paint(canvas, placed);
    } else if (images('${box.props['src']}') case final image?) {
      final size = Size(image.width.toDouble(), image.height.toDouble());
      canvas.drawImageRect(
        image,
        Offset.zero & size,
        _fitted(space, size, fit, box),
        Paint()..filterQuality = FilterQuality.medium,
      );
    }
    canvas.restore();
  }

  Rect _fitted(Rect space, Size own, String fit, Box box) {
    if (fit == 'fill' || own.isEmpty) return space;
    final (x, y) = (space.width / own.width, space.height / own.height);
    final scale = switch (fit) {
      'cover' => math.max(x, y),
      'contain' => math.min(x, y),
      'scale-down' => math.min(1.0, math.min(x, y)),
      _ => 1.0,
    };
    final size = own * scale;
    final place = box.style.map['object-position'] == null
        ? Offset(
            (space.width - size.width) / 2,
            (space.height - size.height) / 2,
          )
        : positionOf(box.style.map['object-position'], space.size, size);
    return (space.topLeft + place) & size;
  }

  void _inkedBackground(Canvas canvas, Offset at, Box box) {
    canvas.saveLayer(null, Paint());
    final start = box.global;
    for (final text in box.all.where((child) => child.isText)) {
      final painter = text.inked ??= painterOf(text, ink: true);
      if (text.holes.isNotEmpty) painter.setPlaceholderDimensions(text.holes);
      painter
        ..layout(minWidth: text.size.width, maxWidth: text.size.width)
        ..paint(canvas, at + text.global - start);
    }
    canvas.saveLayer(null, Paint()..blendMode = BlendMode.srcIn);
    final rect = at & box.size;
    paintBackground(canvas, rect, box.style.shape(rect), box, images);
    canvas
      ..restore()
      ..restore();
  }

  void _marker(Canvas canvas, Offset at, Box box) {
    final kind = box.style.str('list-style-type', 'disc');
    if (kind == 'none') return;
    final style = box.style;
    final middle = (style.lineHeight ?? 1.2) * style.fontSize / 2;
    if (kind == 'decimal') {
      final painter = TextPainter(
        text: TextSpan(text: '${box.number}.', style: style.text(fonts)),
        textDirection: TextDirection.ltr,
      )..layout();
      painter
        ..paint(canvas, at + Offset(-painter.width - 6, 0))
        ..dispose();
      return;
    }
    final centre = at + Offset(-14, middle);
    final radius = style.fontSize * 0.17;
    final paint = Paint()..color = style.colour;
    if (kind == 'square') {
      canvas.drawRect(Rect.fromCircle(center: centre, radius: radius), paint);
    } else {
      if (kind == 'circle') paint.style = PaintingStyle.stroke;
      canvas.drawCircle(centre, radius, paint);
    }
  }

  void _inside(_Recorder recorder, Offset at, Box box) {
    final children = box.children;
    if (children.isEmpty || box.tag == 'svg' || box.tag == 'img') return;
    if (box.clips) recorder.push(box, at);
    final start = at - box.scroll;
    for (final child in children) {
      if (child.layered) continue;
      _self(recorder, start + child.pos, child);
      _inside(recorder, start + child.pos, child);
    }
    if (box.clips) recorder.pop();
    if (box.clips && !box.layered) _bars(recorder.canvas, at, box);
  }

  void _bars(Canvas canvas, Offset at, Box box) {
    final style = box.style;
    if (style.str('scrollbar-width') == 'none') return;
    final range = box.scrollRange;
    final inner = box.inner.shift(at);
    final paint = Paint()..color = style.colour.withValues(alpha: 0.3);
    void bar(Rect thumb) => canvas.drawRRect(
      RRect.fromRectAndRadius(thumb, const Radius.circular(3)),
      paint,
    );
    if (style.scrollsY && range.height > 0.5) {
      final share = inner.height / (inner.height + range.height);
      final length = math.max(20.0, inner.height * share - 4);
      final room = inner.height - 4 - length;
      final top = inner.top + 2 + room * box.scroll.dy / range.height;
      bar(Rect.fromLTWH(inner.right - 7, top, 5, length));
    }
    if (style.scrollsX && range.width > 0.5) {
      final share = inner.width / (inner.width + range.width);
      final length = math.max(20.0, inner.width * share - 4);
      final room = inner.width - 4 - length;
      final left = inner.left + 2 + room * box.scroll.dx / range.width;
      bar(Rect.fromLTWH(left, inner.bottom - 7, length, 5));
    }
  }

  Box? hit(Offset at) {
    final top = root;
    if (top == null || !(Offset.zero & top.size).contains(at)) return null;
    return _hitOwner(top, at) ?? top;
  }

  Box? _hitOwner(Box box, Offset at) {
    var local = at;
    if (!identical(box, root)) {
      if (_turnedAway(box)) return null;
      if (_matrix(box) case final matrix?) {
        final inverse = Matrix4.tryInvert(
          PointerEvent.removePerspectiveTransform(matrix),
        );
        if (inverse == null) return null;
        local = MatrixUtils.transformPoint(inverse, at);
      }
      final path = clipPath(box.style.clip, box.rect);
      if (path != null && !path.contains(local)) return null;
    }
    final start = box.global;
    Box? through(Iterable<Box> layers) {
      for (final layer in layers) {
        var open = true;
        for (var up = layer.anchor; up != null; up = up.anchor) {
          if (up.clips && up.within(box)) {
            open &= innerShape(up, up.global - start).contains(local);
          }
          if (identical(up, box)) break;
        }
        if (!open) continue;
        final place = layer.global - start + _stuck(layer);
        if (_hitOwner(layer, local - place) case final found?) return found;
      }
      return null;
    }

    return through(
          box.layers.reversed.where((layer) => (layer.style.z ?? 0) >= 0),
        ) ??
        _hitFlow(box, local) ??
        through(
          box.layers.reversed.where((layer) => (layer.style.z ?? 0) < 0),
        ) ??
        (_covers(box, local) ? box : null);
  }

  bool _covers(Box box, Offset at) =>
      box.style.touchable &&
      box.style.visible &&
      box.style.shape(box.rect).contains(at);

  Box? _hitFlow(Box box, Offset at) {
    if (box.tag == 'svg') {
      if (!box.rect.contains(at)) return null;
      return SvgPainter(box, fonts).hit(at, box.contentRect);
    }
    if (box.clips && !innerShape(box, Offset.zero).contains(at)) return null;
    final inside = at + box.scroll;
    for (final child in box.children.reversed) {
      if (child.layered || child.shape) continue;
      final local = inside - child.pos;
      if (_hitFlow(child, local) case final found?) return found;
      if (child.isText) {
        if (_hitText(child, local) case final found?) return found;
      } else if (_covers(child, local)) {
        return child;
      }
    }
    return null;
  }

  Box? _hitText(Box box, Offset at) {
    if (box.inlines.isEmpty || !box.rect.contains(at)) return null;
    final place = box.painter!.getPositionForOffset(at).offset;
    var end = 0;
    for (final piece in box.pieces!) {
      end += piece.text.length;
      if (place < end) return piece.atomic ? null : piece.box;
    }
    return null;
  }

  Offset localTo(Box box, Offset at) {
    final chain = <Box>[];
    for (Box? up = box.owner; up != null; up = up.anchor?.owner) {
      chain.add(up);
      if (identical(up, root)) break;
    }
    var local = at;
    var from = Offset.zero;
    for (final owner in chain.reversed) {
      local -= owner.global - from + _stuck(owner);
      from = owner.global;
      if (_matrix(owner) case final matrix? when !identical(owner, root)) {
        final inverse = Matrix4.tryInvert(
          PointerEvent.removePerspectiveTransform(matrix),
        );
        if (inverse != null) local = MatrixUtils.transformPoint(inverse, local);
      }
    }
    return local - (box.global - from);
  }

  Rect boundsOf(Box box) {
    return box.global & box.size;
  }
}

final class _Self {
  _Self(this.entries);

  final List<Object> entries;
}
