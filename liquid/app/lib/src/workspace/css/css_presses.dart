import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';

import 'css_box.dart';
import 'css_input.dart';
import 'css_kinds.dart';

const _firstPause = Duration(milliseconds: 500);
const _nextPause = Duration(milliseconds: 75);

final class CssPresses(final CssInput input) {
  final _active = <Object, int>{};
  Timer? _held;
  (Box, Offset, Size)? _pulled;

  bool get pulls => _pulled != null;

  void stop() {
    _held?.cancel();
    _held = null;
    _pulled = null;
  }

  bool _open(Box host) => !host.disabled && host.props['readOnly'] != true;

  void down(Box hit, PointerEvent event) {
    final at = event.localPosition;
    if (hit.handle?.contains(input.scene.toLocal(hit, at)) ?? false) {
      _pulled = (hit, at, hit.size);
      return;
    }
    input.menus.once(() => _point(input.now(hit), at));
  }

  void _point(Box hit, Offset at) {
    final host = hit.host;
    if (hit.props['field'] != null) return input.moments.point(host, hit);
    if (hit.tag == 'option') return _pick(hit);
    if (hit.tag != spinTag || !_open(host)) return;
    final up = input.scene.toLocal(hit, at).dy < hit.size.height / 2;
    void turn() => input.step(host, up ? 1 : -1);
    turn();
    _held = Timer(_firstPause, () {
      _held = Timer.periodic(_nextPause, (_) => turn());
    });
  }

  bool move(PointerEvent event) {
    if (_pulled case (final given, final from, final size)?) {
      final box = input.now(given);
      final way = box.style.str('resize');
      final by = (event.localPosition - from).scale(box.style.rtl ? -1 : 1, 1);
      final least = 15 * box.style.zoom;
      box.pulled = Size(
        way == 'vertical' ? size.width : math.max(least, size.width + by.dx),
        way == 'horizontal'
            ? size.height
            : math.max(least, size.height + by.dy),
      );
      input.scene.resized(box);
      return true;
    }
    return false;
  }

  void up(Box box) {
    final host = box.host;
    if (!_open(host)) return;
    if (box.tag == cancelTag && box.style.visible) {
      input.changed(host, {'value': ''});
    } else if (box.tag == indicatorTag || host.kind == 'color') {
      input.openers[host.token]?.call();
    }
  }

  static List<Box> _choices(Box list) => [
    for (final box in list.all)
      if (box.tag == 'option' && !_off(box)) box,
  ];

  static bool _off(Box option) => option.chain.any((up) => up.disabled);

  void _pick(Box option) {
    final list = option.chain.where((up) => up.tag == 'select').firstOrNull;
    if (list == null || _off(option) || !list.lists) return;
    final all = _choices(list);
    final at = all.indexOf(option);
    final keys = HardwareKeyboard.instance;
    if (list.props['multiple'] == true && keys.isShiftPressed) {
      final from = math.min(_active[list.token] ?? at, all.length - 1);
      return _choose(
        list,
        all.sublist(math.min(from, at), math.max(from, at) + 1),
      );
    }
    _active[list.token] = at;
    final toggles = keys.isMetaPressed || keys.isControlPressed;
    if (list.props['multiple'] != true || !toggles) {
      return _choose(list, [option]);
    }
    _choose(list, [
      for (final other in all)
        if ((other.props['checked'] == true) != identical(other, option)) other,
    ]);
  }

  void _choose(Box list, List<Box> options) => input.changed(list, {
    'values': [
      for (final option in options)
        '${option.props['value'] ?? _textOf(option)}',
    ],
  });

  static String _textOf(Box option) => [
    for (final child in option.children)
      for (final piece in child.pieces ?? const <Piece>[]) piece.text,
  ].join().trim();

  bool walk(Box list, String name) {
    final all = _choices(list);
    final now =
        _active[list.token] ??
        all.indexWhere((option) => option.props['checked'] == true);
    final to = switch (name) {
      'ArrowUp' => now - 1,
      'ArrowDown' => now + 1,
      'Home' => 0,
      'End' => all.length - 1,
      _ => null,
    };
    if (to == null || all.isEmpty) return false;
    final at = to.clamp(0, all.length - 1);
    _active[list.token] = at;
    _choose(list, [all[at]]);
    input.scrolls.reveal(all[at], 'nearest', 'nearest', smooth: false);
    return true;
  }
}
