import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart' show RenderBox;

import 'css_flow.dart';
import 'css_kinds.dart';
import 'css_layers.dart';
import 'css_layout.dart';
import 'css_lines.dart';
import 'css_motion.dart';
import 'css_record.dart';
import 'css_style.dart';
import 'css_table.dart';
import 'css_value.dart';

enum PieceKind { text, atomic, open, close }

final class Piece {
  const Piece(this.kind, this.host, {this.text = '', this.edge = true});

  const Piece.atomic(this.host)
    : kind = PieceKind.atomic,
      text = '\ufffc',
      edge = true;

  final PieceKind kind;
  final Box host;
  final String text;
  final bool edge;

  bool get atomic => kind == PieceKind.atomic;

  bool get fills => atomic || kind == PieceKind.text;

  CssStyle get style => atomic ? host.parent!.style : host.style;
}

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
  int touch = 0;
  bool picked = false;
  Size? pulled;
  TableGrid? grid;
  GridCell? cell;
  Json? tabled;

  Object token = Object();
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
  EdgeInsets inset = EdgeInsets.zero;
  Offset scroll = Offset.zero;
  double bar = 0;
  BoxLayout? layout;

  TextFlow? flow;
  InlineLines? lines;
  Motion? motion;
  RenderBox? child;
  (ui.Picture, bool)? drawing;
  Object? shapeCache;

  Box? strip;
  Box? run;
  bool layered = false;
  bool heavy = false;
  late Box owner;
  List<Box> layers = [];
  Record? record;
  int number = 1;
  bool contains = false;
  CssStyle? markerStyle;
  String? markerText;

  bool get isText => pieces != null;

  Rect get rect => Offset.zero & size;

  Rect get frame => inset.deflateRect(rect);

  Rect get inner => border.deflateRect(rect);

  Rect get contentRect => padding.deflateRect(inner);

  Size get scrollRange => replaced
      ? Size.zero
      : Size(
          math.max(0, content.width - (size.width - border.right)),
          math.max(0, content.height - (size.height - border.bottom)),
        );

  bool get clips => strip == null && (style.clipsX || style.clipsY);

  Offset get shift {
    final around = strip?.parent?.contentRect;
    if (around == null || style.position != 'relative') return Offset.zero;
    double along(String near, String far, double basis) {
      double? edge(String side) => switch (style.map[side]) {
        null || 'auto' => null,
        final value => resolve(value, basis),
      };
      return edge(near) ?? -(edge(far) ?? 0);
    }

    return Offset(
      along('left', 'right', around.width),
      along('top', 'bottom', around.height),
    );
  }

  Box? get around => layered && strip != null ? this : run;

  Offset get drift => switch (run) {
    final run? => run.shift + run.drift,
    null => Offset.zero,
  };

  Offset get global {
    var at = pos + shift + drift;
    for (var up = anchor; up != null; up = up.anchor) {
      at += up.pos + up.drift - up.scroll;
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

  bool get marked => style.display == 'list-item';

  bool atomic = false;

  late final bool _item = const {
    'flex',
    'inline-flex',
    'grid',
    'inline-grid',
  }.contains(parent?.base.display);

  late final bool alone = atomic || parent == null || _item;

  int? get z => isRoom
      ? _above
      : style.positioned || _item
      ? style.z
      : null;

  bool get stacks => style.stacks || z != null;

  bool get heading => _heading.hasMatch(tag);

  String? word(String name) =>
      props[name] is String ? props[name]! as String : null;

  bool get disabled => props['disabled'] == true;

  Iterable<Box> get all sync* {
    yield this;
    yield* inlines;
    for (final child in children) {
      yield* child.all;
    }
  }
}

const _above = 1 << 40;

final _heading = RegExp(r'^h[1-6]$');

const markerTag = '::marker';
