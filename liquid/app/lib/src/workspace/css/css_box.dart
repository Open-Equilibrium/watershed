import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter/rendering.dart' show RenderBox;

import 'css_bitmap.dart';
import 'css_columns.dart';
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

enum PieceKind { text, atomic, float, open, close, spot }

final class Piece {
  const Piece(this.kind, this.host, {this.text = '', this.edge = true})
    : joints = const [];

  Piece.joined(Piece before, String text)
    : kind = before.kind,
      host = before.host,
      text = '${before.text}$text',
      joints = [...before.joints, before.text.length],
      edge = true;

  const Piece.atomic(this.host)
    : kind = PieceKind.atomic,
      text = '\ufffc',
      joints = const [],
      edge = true;

  const Piece.float(this.host)
    : kind = PieceKind.float,
      text = '',
      joints = const [],
      edge = true;

  const Piece.spot(this.host)
    : kind = PieceKind.spot,
      text = '',
      joints = const [],
      edge = false;

  final PieceKind kind;
  final Box host;
  final String text;
  final List<int> joints;
  final bool edge;

  bool get atomic => kind == PieceKind.atomic;

  bool get holds => atomic || kind == PieceKind.float;

  bool get leans =>
      kind == PieceKind.spot &&
      (host.base.display.startsWith('inline') || host.parent!.flat);
  bool get fills => atomic || kind == PieceKind.text;

  CssStyle get style => atomic ? host.parent!.style : host.style;
}

typedef Window = ({double from, double view, double tall});

typedef CrossedRoom = ({double? along, double? across, EdgeInsets padding});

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
  CrossedRoom? room;
  Window? window;
  TableGrid? grid;
  GridCell? cell;
  ColumnStrip? columns;
  Json? tabled;

  Object token = Object();
  Box? parent;
  List<Box> children = [];
  List<Box> inlines = const [];
  bool shape = false;
  Json? choosing;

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
  Offset childPlace = Offset.zero;
  (ui.Picture, bool)? drawing;
  CanvasBitmap? bitmap;
  Object? shapeCache;

  CssStyle? get moved => identical(style, base) ? null : style;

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

  Rect get frame => (parent == null ? _around : inset).deflateRect(rect);

  EdgeInsets get _around {
    if (style.display != 'block' || style.clipsX || style.clipsY) return inset;
    final flow = children.where((c) => !c.style.loose && !c.style.floats);
    if (flow.isEmpty || flow.any((child) => child.isText)) return inset;
    final edge = border + padding;
    final sized = const [
      'height',
      'min-height',
    ].any((name) => !const [null, 'auto', 0].contains(style.map[name]));
    final last = flow.last;
    return EdgeInsets.only(
      top: edge.top > 0 ? 0 : math.max(0, flow.first.pos.dy),
      bottom: edge.bottom > 0 || sized
          ? 0
          : math.max(0, size.height - last.pos.dy - last.size.height),
    );
  }

  Rect get inner => border.deflateRect(rect);

  Rect get contentRect => padding.deflateRect(inner);

  Size get scrollRange => replaced
      ? Size.zero
      : Size(
          math.max(0, content.width - inner.width),
          math.max(0, content.height - inner.height),
        );

  double get leftmost => style.rtl || style.vertical ? -scrollRange.width : 0;

  Offset bounded(Offset at) {
    final (range, left) = (scrollRange, leftmost);
    return Offset(
      at.dx.clamp(left, left + range.width),
      at.dy.clamp(0, range.height),
    );
  }

  bool get clips => !flat && (style.clipsX || style.clipsY);

  Box get home => flat ? anchor!.anchor! : this;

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

  bool get marked => style.display == 'list-item';

  bool atomic = false;

  bool flat = false;
  Box? held;

  late final bool _item = const {
    'flex',
    'inline-flex',
    'grid',
    'inline-grid',
  }.contains(parent?.base.display);

  Box get top {
    var box = this;
    while (box.parent != null && box.parent!.tag != 'img') {
      box = box.parent!;
    }
    return box;
  }

  late final Map<String, Box> named = () {
    final found = <String, Box>{};
    for (final box in all) {
      if (box.props['id'] case final Object id) {
        found.putIfAbsent('$id', () => box);
      }
    }
    return found;
  }();

  late final bool alone = atomic || parent == null || _item || base.floats;

  int? get z => isRoom
      ? _above
      : style.positioned || _item
      ? style.z
      : null;

  bool get stacks =>
      style.stacks ||
      z != null ||
      tag == stripTag ||
      (parent?.style.deepens ?? false) && (style.positioned || style.turns);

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
