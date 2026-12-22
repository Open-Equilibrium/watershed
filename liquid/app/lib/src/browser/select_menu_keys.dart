import 'package:flutter/services.dart';

import 'server_view.dart';

class SelectMenuKeys {
  String? _menu;
  int? _marked;
  final _held = <PhysicalKeyboardKey>{};

  int? markedIn(ServerSelectMenu menu) =>
      menu.id == _menu ? _marked : menu.selected;

  bool handles(KeyEvent event, ServerView view) {
    if (event is KeyUpEvent) return _held.remove(event.physicalKey);
    final menu = view.selectMenu;
    if (menu == null) return _held.contains(event.physicalKey);
    final at = markedIn(menu);
    final last = menu.options.length - 1;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _mark(menu, _enabled(menu, (at ?? -1) + 1, 1));
      case LogicalKeyboardKey.arrowUp:
        _mark(menu, _enabled(menu, (at ?? last + 1) - 1, -1));
      case LogicalKeyboardKey.home:
        _mark(menu, _enabled(menu, 0, 1));
      case LogicalKeyboardKey.end:
        _mark(menu, _enabled(menu, last, -1));
      case LogicalKeyboardKey.enter ||
          LogicalKeyboardKey.numpadEnter ||
          LogicalKeyboardKey.space:
        if (at != null && at >= 0 && at <= last && !menu.options[at].disabled) {
          view.choose(at);
        }
      case LogicalKeyboardKey.escape || LogicalKeyboardKey.tab:
        view.closeSelectMenu();
      default:
        final typed = event.character?.toLowerCase();
        if (typed == null || typed.isEmpty) return false;
        _mark(menu, _startingWith(menu, typed, at ?? -1));
    }
    _held.add(event.physicalKey);
    return true;
  }

  void _mark(ServerSelectMenu menu, int? index) {
    if (index == null) return;
    _menu = menu.id;
    _marked = index;
  }

  int? _enabled(ServerSelectMenu menu, int from, int by) {
    for (var at = from; at >= 0 && at < menu.options.length; at += by) {
      if (!menu.options[at].disabled) return at;
    }
    return null;
  }

  int? _startingWith(ServerSelectMenu menu, String typed, int after) {
    final count = menu.options.length;
    for (var step = 1; step <= count; step++) {
      final at = (after + step) % count;
      final option = menu.options[at];
      if (!option.disabled && option.label.toLowerCase().startsWith(typed)) {
        return at;
      }
    }
    return null;
  }
}
