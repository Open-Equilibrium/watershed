import 'package:flutter/widgets.dart';

enum FocusArea { sidebar, content, input, details, panel }

class FocusAreas {
  FocusAreas({required this.shared, required this.starts}) {
    FocusManager.instance.addListener(_remember);
  }

  final Map<FocusArea, FocusNode> shared;
  final Map<FocusArea, VoidCallback> starts;

  late final _nodes = {
    for (final area in FocusArea.values)
      area: shared[area] ?? FocusNode(debugLabel: 'area ${area.name}'),
  };
  final _last = <FocusArea, FocusNode>{};
  FocusArea? _at;

  Widget around(FocusArea area, Widget child) => Focus(
    focusNode: _nodes[area],
    canRequestFocus: false,
    skipTraversal: true,
    child: child,
  );

  FocusArea? _areaOf(FocusNode node) {
    for (final ancestor in [node, ...node.ancestors]) {
      for (final MapEntry(:key, :value) in _nodes.entries) {
        if (identical(value, ancestor)) return key;
      }
    }
    return null;
  }

  void _remember() {
    final focused = FocusManager.instance.primaryFocus;
    if (focused == null) return;
    final area = _areaOf(focused);
    if (area == null) return;
    _last[area] = focused;
    _at = area;
  }

  static bool _visible(FocusNode node) {
    final context = node.context;
    return context != null && context.mounted && Visibility.of(context);
  }

  Iterable<FocusNode> _within(FocusArea area) => _nodes[area]!
      .traversalDescendants
      .where((node) => _visible(node) && _areaOf(node) == area);

  bool _shown(FocusArea area) =>
      _visible(_nodes[area]!) && _within(area).isNotEmpty;

  void _enter(FocusArea area) {
    final last = _last[area];
    if (last != null &&
        last.canRequestFocus &&
        _visible(last) &&
        _areaOf(last) == area) {
      return last.requestFocus();
    }
    if (starts[area] case final start?) return start();
    _within(area).reduce((first, node) {
      final a = first.rect;
      final b = node.rect;
      return b.top < a.top || (b.top == a.top && b.left < a.left)
          ? node
          : first;
    }).requestFocus();
  }

  void move(int by) {
    final areas = [
      for (final area in FocusArea.values)
        if (_shown(area)) area,
    ];
    if (areas.isEmpty) return;
    final focused = FocusManager.instance.primaryFocus;
    final current = (focused == null ? null : _areaOf(focused)) ?? _at;
    final at = current == null ? -1 : areas.indexOf(current);
    _enter(
      at < 0
          ? (by > 0 ? areas.first : areas.last)
          : areas[(at + by) % areas.length],
    );
  }

  void dispose() {
    FocusManager.instance.removeListener(_remember);
    for (final MapEntry(:key, :value) in _nodes.entries) {
      if (!shared.containsKey(key)) value.dispose();
    }
  }
}
