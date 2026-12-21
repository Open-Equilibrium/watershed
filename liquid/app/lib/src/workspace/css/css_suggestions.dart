import 'package:flutter/widgets.dart';

import '../../menu.dart';
import 'css_box.dart';
import 'css_limits.dart';

typedef Suggestion = ({String value, String label});

List<Suggestion> suggestionsOf(Box box, String typed) {
  final wanted = typed.toLowerCase();
  return [
    for (final pair in (box.props['choices'] as List?)?.take(maxChoices) ?? [])
      if (pair case [final String value, final String label]
          when value.toLowerCase().contains(wanted) ||
              label.toLowerCase().contains(wanted))
        (value: value, label: label),
  ];
}

final class Suggestions {
  Suggestions({required this.offered, required this.onTake});

  final List<Suggestion> Function() offered;
  final ValueChanged<String> onTake;
  final shown = OverlayPortalController();
  final chosen = ValueNotifier(-1);

  bool get open => shown.isShowing;

  void show() {
    chosen.value = -1;
    if (offered().isEmpty) return close();
    if (!open) shown.show();
  }

  void close() {
    if (open) shown.hide();
  }

  void dispose() => chosen.dispose();

  void _take(int at) {
    close();
    onTake(offered()[at].value);
  }

  bool act(String key) {
    final by = switch (key) {
      'ArrowDown' => 1,
      'ArrowUp' => -1,
      _ => 0,
    };
    if (!open) {
      if (by != 0 && offered().isNotEmpty) {
        show();
        return open;
      }
      return false;
    }
    if (by != 0) {
      final count = offered().length;
      chosen.value = chosen.value < 0 && by < 0
          ? count - 1
          : (chosen.value + by) % count;
      return true;
    }
    final at = chosen.value;
    close();
    if (key == 'Enter' && at >= 0) {
      onTake(offered()[at].value);
      return true;
    }
    return key == 'Escape';
  }

  Widget around(double width, Widget child) => AnchoredMenu(
    controller: shown,
    onTapOutside: (_) => close(),
    menu: (context) => ListenableBuilder(
      listenable: chosen,
      builder: (context, _) {
        final all = offered();
        return Picker(
          count: all.length,
          chosen: chosen.value,
          onChoose: (at) => chosen.value = at,
          onTake: _take,
          width: width,
        ).menu(
          framed: true,
          (at, take) => MenuRow(
            label: all[at].value,
            detail: all[at].label == all[at].value ? null : all[at].label,
            onTap: take,
          ),
        );
      },
    ),
    child: child,
  );
}
