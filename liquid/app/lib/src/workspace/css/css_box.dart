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

enum PieceKind() {
  text,
  atomic,
  float,
  open,
  close,
  spot,
}

final class Piece {
  const Piece(this.kind, this.host, {this.text = '', this.edge = true})
    : joints = const [],
      look = null;

  Piece.leading(Piece plain, CssStyle this.look, String? text)
    : kind = plain.kind,
      host = plain.host,
      text = text ?? plain.text,
      joints = plain.joints,
      edge = plain.edge;

  Piece.joined(Piece before, String text)
    : kind = before.kind,
      host = before.host,
      text = '${before.text}$text',
      joints = [...before.joints, before.text.length],
      look = null,
      edge = true;

  Piece.closing(Piece whole)
    : kind = whole.kind,
      host = whole.host,
      text = whole.text.substring(0, whole.text.length - 1),
      joints = whole.joints,
      look = null,
      edge = whole.edge;

  const Piece.atomic(this.host, [this.text = '\ufffc'])
    : kind = .atomic,
      joints = const [],
      look = null,
      edge = true;

  const Piece.float(this.host)
    : kind = .float,
      text = '',
      joints = const [],
      look = null,
      edge = true;

  const Piece.spot(this.host)
    : kind = .spot,
      text = '',
      joints = const [],
      look = null,
      edge = false;

  final PieceKind kind;
  final Box host;
  final String text;
  final List<int> joints;
  final bool edge;
  final CssStyle? look;

  bool get atomic => kind == .atomic;

  bool get holds => atomic || kind == .float;

  bool get leans => kind == .spot && (host.base.inlined || host.parent!.flat);
  bool get absent => (host.atomic || host.flat) && host.hidden;
  bool get fills => (atomic || kind == .text) && !absent;

  CssStyle get style => look ?? (atomic ? host.parent!.style : host.style);
}

typedef Window = ({double from, double view, double tall});

typedef CrossedRoom = ({double? along, double? across, EdgeInsets padding});

const rubyTag = '#ruby';
const unboxedTag = '#unboxed';
const wordsTag = '#words';

final class Box(
  final String tag,
  final Json props,
  var CssStyle base, {
  final Json? origin,
  final List<Piece>? pieces,
}) {
  this : style = base;

  CssStyle style;
  bool? given;
  CssStyle? placeholder;
  int? id;
  int sensitive = 0;
  int touch = 0;
  bool picked = false;
  Map<int, TextRange>? selection;
  Size? pulled;
  CrossedRoom? room;
  Window? window;
  TableGrid? grid;
  GridCell? cell;
  ColumnStrip? columns;
  Json? tabled;
  bool crowded = false;
  Json? placedBefore;
  ({Json node, bool standing})? source;

  Object token = Object();
  Box? parent;
  Box? through;
  List<Box> unboxed = const [];
  List<Box> direct = const [];
  List<Box> children = [];
  List<Box> inlines = const [];
  bool shape = false;
  Json? choosing;

  int node = -1;
  Box? anchor;
  Offset pos = .zero;
  Size size = .zero;
  Size content = .zero;
  EdgeInsets border = .zero;
  EdgeInsets padding = .zero;
  EdgeInsets inset = .zero;
  Offset scroll = .zero;
  double bar = 0;
  BoxLayout? layout;

  TextFlow? flow;
  double? basis;
  InlineLines? lines;
  Motion? motion;
  Glide? glide;
  RenderBox? child;
  Offset childPlace = .zero;
  (ui.Picture, bool)? drawing;
  CanvasBitmap? bitmap;
  Object? shapeCache;

  CssStyle? get moved => identical(style, base) ? null : style;

  bool layered = false;
  bool heavy = false;
  late Box owner;
  List<Box> layers = [];
  (Rect?,)? reach;
  Record? _record;

  Record? get record => _record;

  set record(Record? next) {
    if (!identical(next, _record)) release(_record);
    _record = next;
  }

  int number = 1;
  bool contains = false;
  CssStyle? markerStyle;
  String? markerText;

  bool get isText => pieces != null;

  CssStyle? leading;

  List<Piece> leads = const [];

  late final List<Piece> drawn = leads.isEmpty
      ? pieces!
      : [...pieces!, ...leads];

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
    return .only(
      top: edge.top > 0 ? 0 : math.max(0, flow.first.pos.dy),
      bottom: edge.bottom > 0 || sized
          ? 0
          : math.max(0, size.height - last.pos.dy - last.size.height),
    );
  }

  Rect get inner => border.deflateRect(rect);

  Rect get contentRect => padding.deflateRect(inner);

  Size get scrollRange => replaced
      ? .zero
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

  bool gone = false;

  Box? get cutBy {
    for (Box? up = this; up != null; up = up.anchor) {
      if (up.gone) return up.anchor;
    }
    return null;
  }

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

  bool get hidden => style.hidden || (parent?.flat ?? false) && parent!.hidden;

  Box? get giver => through ?? parent;

  bool get vanishes =>
      base.vanishes ||
      (through?.vanishes ?? false) ||
      parent?.tag == unboxedTag && parent!.vanishes;

  bool get visible => tag == wordsTag
      ? through!.visible
      : given == null || (motion?.touched.contains('visibility') ?? false)
      ? style.visible
      : given!;

  bool? get lent => visible == base.visible ? null : visible;

  bool? _within;

  bool get _item => _within ??= const {
    'flex',
    'inline-flex',
    'grid',
    'inline-grid',
  }.contains(parent?.base.display);

  void leave() {
    parent = null;
    atomic = false;
    _within = null;
    room = null;
    if (crowded) style = base;
    crowded = false;
    if (grid != null) return;
    placedBefore = tabled;
    tabled = cell = null;
  }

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

  bool get alone => atomic || parent == null || _item || base.floats;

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

  late final bool clones = style.str('box-decoration-break') == 'clone';

  bool get heading => _heading.hasMatch(tag);

  String? word(String name) =>
      props[name] is String ? props[name]! as String : null;

  bool get disabled => props['disabled'] == true;

  void unlay() {
    flow = null;
    basis = null;
    lines = null;
    layout = null;
    record = null;
  }

  List<Box> get all {
    final found = <Box>[];
    void add(Box box) {
      found
        ..add(box)
        ..addAll(box.inlines);
      box.children.forEach(add);
    }

    add(this);
    return found;
  }
}

const _above = 1 << 40;

final _heading = RegExp(r'^h[1-6]$');

const markerTag = '::marker';
