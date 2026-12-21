import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart' show RenderBox;

import 'css_layout.dart';
import 'css_motion.dart';
import 'css_style.dart';
import 'css_value.dart';

typedef Piece = ({String text, CssStyle style, Box? box, bool atomic});

final class Box {
  Box(this.tag, this.props, this.base, {this.id, this.pieces}) : style = base;

  final String tag;
  final Json props;
  final int? id;
  final List<Piece>? pieces;
  CssStyle base;
  CssStyle style;
  CssStyle? placeholder;
  int sensitive = 0;

  Box? parent;
  List<Box> children = [];
  List<Box> inlines = const [];
  bool shape = false;
  Json? kit;

  int node = -1;
  Box? anchor;
  Offset pos = Offset.zero;
  Size size = Size.zero;
  Size content = Size.zero;
  EdgeInsets border = EdgeInsets.zero;
  EdgeInsets padding = EdgeInsets.zero;
  Offset scroll = Offset.zero;
  BoxLayout? layout;

  TextPainter? painter;
  TextPainter? inked;
  List<PlaceholderDimensions> holes = const [];
  Motion? motion;
  RenderBox? child;
  (ui.Picture, bool)? drawing;
  Object? shapeCache;

  bool layered = false;
  bool heavy = false;
  late Box owner;
  List<Box> layers = [];
  List<Object>? entries;
  int number = 1;

  bool get isText => pieces != null;

  Rect get rect => Offset.zero & size;

  Rect get inner => border.deflateRect(rect);

  Rect get contentRect => padding.deflateRect(inner);

  Size get scrollRange => Size(
    math.max(0, content.width - (size.width - border.right)),
    math.max(0, content.height - (size.height - border.bottom)),
  );

  bool get clips => style.clipsX || style.clipsY;

  Offset get global {
    var at = pos;
    for (var up = anchor; up != null; up = up.anchor) {
      at += up.pos - up.scroll;
    }
    return at;
  }

  bool within(Box other) {
    for (Box? up = this; up != null; up = up.parent) {
      if (identical(up, other)) return true;
    }
    return false;
  }

  int? handler(String name) => switch (props[name]) {
    {'handler': final int id} => id,
    _ => null,
  };

  int? get canvas => switch (props['draw']) {
    {'canvas': final int index} => index,
    _ => null,
  };

  bool get disabled => props['disabled'] == true;

  Iterable<Box> get all sync* {
    yield this;
    yield* inlines;
    for (final child in children) {
      yield* child.all;
    }
  }
}

const widgets = {'input', 'textarea', 'select'};
const replaced = {'img', 'canvas', 'svg', ...widgets};

final class BoxBuilder {
  BoxBuilder(this.styles);

  final List<CssStyle> styles;

  CssStyle _style(Json node) => styles[node['s']! as int];

  Box root(Json tree) => _element(tree);

  Box _element(Json node) {
    final tag = node['type']! as String;
    final props = node['props']! as Json;
    final box = Box(tag, props, _style(node), id: node['id'] as int?)
      ..sensitive = (node['d'] as int?) ?? 0;
    if (node['ph'] case final int hint) box.placeholder = styles[hint];
    final children = (node['children'] as List?) ?? const [];
    if (RegExp('^[A-Z]').hasMatch(tag)) {
      box.kit = node;
      return box;
    }
    if (tag == 'svg') {
      _shapes(box, children);
      return box;
    }
    if (tag == 'img') {
      for (final child in children.whereType<Json>()) {
        _adopt(box, _element(child));
      }
      return box;
    }
    if (replaced.contains(tag)) {
      if (tag == 'select') box.kit = node;
      return box;
    }
    _fill(box, children);
    return box;
  }

  void _shapes(Box box, List<Object?> children) {
    for (final child in children) {
      if (child is! Json) {
        if ('$child'.trim().isEmpty) continue;
        _adopt(box, Box('#text', {'text': '$child'}, box.base)..shape = true);
        continue;
      }
      final made =
          Box(
              child['type']! as String,
              child['props']! as Json,
              _style(child),
              id: child['id'] as int?,
            )
            ..shape = true
            ..sensitive = (child['d'] as int?) ?? 0;
      _adopt(box, made);
      _shapes(made, (child['children'] as List?) ?? const []);
    }
  }

  void _adopt(Box parent, Box child) {
    child.parent = parent;
    parent.children.add(child);
  }

  Iterable<Object?> _flat(List<Object?> children) sync* {
    for (final child in children) {
      if (child is Json && child['s'] != null) {
        final display = _style(child).display;
        if (display == 'none') continue;
        if (display == 'contents') {
          yield* _flat((child['children'] as List?) ?? const []);
          continue;
        }
      }
      yield child;
    }
  }

  void _fill(Box box, List<Object?> children) {
    final items = const {
      'flex',
      'inline-flex',
      'grid',
      'inline-grid',
    }.contains(box.base.display);
    final run = _Run(this, box);
    var count = number(box.props['start'], 1).toInt();
    for (final child in _flat(children)) {
      if (child is! Json) {
        run.text('$child', box.base, null);
        continue;
      }
      final style = _style(child);
      final loose = style.position == 'absolute' || style.position == 'fixed';
      if (!items && !loose && style.display.startsWith('inline')) {
        run.element(child, style, box);
        continue;
      }
      if (!loose) run.end();
      final made = _element(child);
      if (style.display == 'list-item') made.number = count++;
      _adopt(box, made);
    }
    run.end();
    if (items && box.children.any((child) => child.base.n('order') != 0)) {
      final order = [...box.children];
      final places = {for (final (index, child) in order.indexed) child: index};
      order.sort((a, b) {
        final by = a.base.n('order').compareTo(b.base.n('order'));
        return by != 0 ? by : places[a]!.compareTo(places[b]!);
      });
      box.children = order;
    }
  }
}

final class _Run {
  _Run(this.builder, this.box);

  final BoxBuilder builder;
  final Box box;
  var pieces = <Piece>[];
  var inlines = <Box>[];
  var spaced = true;

  void text(String raw, CssStyle style, Box? owner) {
    final wrap = style.str('white-space', 'normal');
    var text = raw;
    if (wrap == 'normal' || wrap == 'nowrap') {
      text = text.replaceAll(RegExp(r'[ \t\n\r]+'), ' ');
      if (spaced && text.startsWith(' ')) text = text.substring(1);
      if (text.isEmpty) return;
      spaced = text.endsWith(' ');
    } else {
      if (wrap == 'pre-line') text = text.replaceAll(RegExp('[ \t]+'), ' ');
      spaced = false;
    }
    text = switch (style.str('text-transform')) {
      'uppercase' => text.toUpperCase(),
      'lowercase' => text.toLowerCase(),
      'capitalize' => text.replaceAllMapped(
        RegExp(r'(^|[\s-])(\p{L})', unicode: true),
        (found) => '${found[1]}${found[2]!.toUpperCase()}',
      ),
      _ => text,
    };
    if (style.str('word-break') == 'break-all') {
      text = text.split('').join('\u200b');
    }
    pieces.add((text: text, style: style, box: owner, atomic: false));
  }

  void element(Json node, CssStyle style, Box owner) {
    final tag = node['type']! as String;
    if (tag == 'br') {
      pieces.add((text: '\n', style: box.base, box: null, atomic: false));
      spaced = true;
      return;
    }
    final children = (node['children'] as List?) ?? const [];
    final whole =
        style.display != 'inline' ||
        replaced.contains(tag) ||
        RegExp('^[A-Z]').hasMatch(tag) ||
        style.bordered ||
        style.positioned ||
        style.stacks ||
        style.str('vertical-align', 'baseline') != 'baseline' ||
        style.background != null ||
        style.list('background-image').isNotEmpty ||
        const [
          'padding-left',
          'padding-right',
          'padding-top',
          'padding-bottom',
          'margin-left',
          'margin-right',
        ].any((name) => !same(style.map[name] ?? 0, 0)) ||
        children.whereType<Json>().any(
          (child) =>
              child['s'] != null &&
              !builder._style(child).display.startsWith('inline'),
        );
    if (whole) {
      final made = builder._element(node)..parent = owner;
      pieces.add((text: '\ufffc', style: style, box: made, atomic: true));
      spaced = false;
      return;
    }
    final made = Box(tag, node['props']! as Json, style, id: node['id'] as int?)
      ..sensitive = (node['d'] as int?) ?? 0
      ..parent = owner;
    inlines.add(made);
    for (final child in builder._flat(children)) {
      if (child is Json) {
        element(child, builder._style(child), made);
      } else {
        text('$child', style, made);
      }
    }
  }

  void end() {
    var list = pieces;
    pieces = [];
    spaced = true;
    final wrap = box.base.str('white-space', 'normal');
    if (wrap == 'normal' || wrap == 'nowrap') {
      while (list.isNotEmpty && !list.last.atomic) {
        final last = list.last;
        final text = last.text.endsWith(' ')
            ? last.text.substring(0, last.text.length - 1)
            : last.text;
        if (text == last.text) break;
        list = [
          ...list.take(list.length - 1),
          if (text.isNotEmpty)
            (text: text, style: last.style, box: last.box, atomic: false),
        ];
      }
    }
    final held = inlines;
    inlines = [];
    if (list.isEmpty) return;
    final made = Box('#text', const {}, box.base, pieces: list)
      ..inlines = held
      ..children = [
        for (final piece in list)
          if (piece.atomic) piece.box!,
      ];
    builder._adopt(box, made);
  }
}

final class BoxLayout {
  BoxLayout(this.root, this.host) {
    _visit(root);
    _encoded = [for (final box in boxes) _style(box)];
    _tree = LayoutTree([
      for (final (index, box) in boxes.indexed)
        {
          's': _encoded[index],
          'c': [for (final child in _inside(box)) child.node],
          'm': _measured(box),
        },
    ]);
  }

  final Box root;
  final LayoutHost host;
  final boxes = <Box>[];
  late List<Json> _encoded;
  late final LayoutTree _tree;
  Float32List? _out;
  (double, double)? _space;
  var _stale = true;

  static bool _measured(Box box) =>
      box.isText || box.kit != null || replaced.contains(box.tag);

  static Iterable<Box> _inside(Box box) =>
      _measured(box) ? const [] : box.children;

  void _visit(Box box) {
    box
      ..node = boxes.length
      ..layout = this;
    boxes.add(box);
    _inside(box).forEach(_visit);
  }

  Json _style(Box box) {
    if (box.isText) return const {};
    final style = box.style.layout;
    if (!replaced.contains(box.tag)) return style;
    final made = {...style, 'replaced': true};
    final natural = host.natural(box);
    if (box.tag != 'input' && box.tag != 'textarea' && box.tag != 'select') {
      final (width, height) = (box.props['width'], box.props['height']);
      if (width != null) made['width'] ??= number(width);
      if (height != null) made['height'] ??= number(height);
      if (natural != null && natural.height > 0 && natural.width > 0) {
        made['aspect-ratio'] ??= natural.width / natural.height;
      }
    }
    return made;
  }

  void restyle(Box box) {
    final style = _style(box);
    if (same(style, _encoded[box.node])) return;
    _encoded[box.node] = style;
    _tree.style(box.node, style);
    _stale = true;
  }

  void dirty(Box box) {
    _tree.dirty(box.node);
    _stale = true;
  }

  Size compute(double width, double height) {
    if (_stale || _space != (width, height)) {
      _space = (width, height);
      _stale = false;
      _out = _tree.compute(
        width,
        height,
        (node, knownWidth, knownHeight, width, height) =>
            host.measure(boxes[node], knownWidth, knownHeight, width, height),
      );
      _apply();
    }
    return root.size;
  }

  void _apply() {
    final out = _out!;
    for (final (index, box) in boxes.indexed) {
      final at = index * layoutFields;
      double f(int field) => out[at + field];
      if (index > 0) {
        box
          ..anchor = boxes[f(0).toInt()]
          ..pos = Offset(f(1), f(2));
      }
      box
        ..size = Size(f(3), f(4))
        ..content = Size(f(5), f(6))
        ..border = EdgeInsets.fromLTRB(f(7), f(8), f(9), f(10))
        ..padding = EdgeInsets.fromLTRB(f(11), f(12), f(13), f(14));
      final range = box.scrollRange;
      box.scroll = Offset(
        box.scroll.dx.clamp(0, range.width),
        box.scroll.dy.clamp(0, range.height),
      );
      if (box.isText) host.settle(box);
    }
  }
}

abstract interface class LayoutHost {
  (double, double, double) measure(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
    double height,
  );

  Size? natural(Box box);

  void settle(Box box);
}
