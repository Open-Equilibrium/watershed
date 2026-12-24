import 'dart:math' as math;
import 'dart:ui';

import 'css_box.dart';
import 'css_kinds.dart';
import 'css_layout.dart';
import 'css_style.dart';

const roomTag = '#room';
const backdropTag = '::backdrop';
const _breath = 48.0;

final _room = CssStyle(const {
  'display': 'block',
  'position': 'absolute',
  'pointer-events': 'none',
  'z-index': 0,
});

final class TopLayer() {
  final _held = <(num, Box?, Box)>[];

  int get length => _held.length;

  void add(num order, Box dialog, CssStyle? backdrop) => _held.add((
    order,
    backdrop == null
        ? null
        : (Box(backdropTag, const {}, _pinned(backdrop))..parent = dialog),
    dialog..base = dialog.style = _pinned(dialog.base),
  ));

  static CssStyle _pinned(CssStyle style) =>
      style.loose ? style : CssStyle({...style.map, 'position': 'fixed'});

  void settle(Box root) {
    _held.sort((one, other) => one.$1.compareTo(other.$1));
    for (final (_, backdrop, dialog) in _held) {
      for (final box in [?backdrop, dialog]) {
        root.children.add(
          Box(roomTag, {'key': '${box.tag} ${dialog.props['ref']}'}, _room)
            ..parent = root
            ..children = [box],
        );
      }
    }
  }
}

extension Rooms on Box {
  bool get isRoom => tag == roomTag;

  Iterable<Box> get rooms => children.where((child) => child.isRoom);

  Box? get modal => rooms.lastOrNull?.children.single;

  Box? get layer => chain.where((up) => up.isLayer).firstOrNull;

  bool get isLayer => modalOrder != null;

  num? get modalOrder => tag != 'dialog'
      ? null
      : switch (props['modal']) {
          final num order => order,
          _ => null,
        };
}

double layRooms(
  Box root,
  LayoutHost host,
  Size size,
  double view,
  double from,
) {
  final rooms = root.rooms.toList();
  if (rooms.isEmpty) return size.height;
  void lay(Box room, double height) {
    final wanted = Size(size.width, height);
    final layout = room.layout ??= BoxLayout(room, host);
    if (room.pulled != wanted) {
      room.pulled = wanted;
      layout.restyle(room);
    }
    layout.compute(size.width, height);
    room.anchor = root;
  }

  final dialogs = rooms.where((room) => room.children.single.tag == 'dialog');
  var tall = size.height;
  for (final room in dialogs) {
    lay(room, view);
    final wanted = room.children.single.size.height + _breath * root.style.zoom;
    tall = math.max(tall, math.min(view, wanted));
  }
  for (final room in rooms) {
    final held = room.children.single.tag == 'dialog';
    lay(room, held ? math.min(view, tall) : tall);
  }
  moveRooms(root, tall, from);
  return tall;
}

bool moveRooms(Box root, double tall, double from) {
  var moved = false;
  for (final room in root.rooms) {
    final top = from.clamp(0.0, math.max(0.0, tall - room.size.height));
    if (room.pos.dy == top) continue;
    room.pos = Offset(0, top.toDouble());
    moved = true;
  }
  return moved;
}
