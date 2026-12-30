import 'css_box.dart';
import 'css_control.dart';
import 'css_kinds.dart';
import 'css_value.dart';
import 'css_words.dart';

final _space = RegExp(r'\s+');

final class Names(final Json? _tree, Iterable<Box> all) {
  this {
    for (final box in all) {
      if (box.props['id'] case final Object id) {
        _ids.putIfAbsent('$id', () => box);
      }
    }
    final used = <Box>{};
    for (final box in all) {
      if (box.tag != 'label' && !box.acts) continue;
      Box? label = box;
      while (label != null && label.tag != 'label') {
        label = label.parent;
      }
      if (label == null || unspoken(label)) continue;
      final named = label.props['htmlFor'];
      final field = named == null
          ? (box.acts && box.kind != 'hidden' && used.add(label) ? box : null)
          : (identical(box, label) ? _ids['$named'] : null);
      if (field != null) (_labels[field] ??= []).add(label);
    }
  }

  final _ids = <String, Box>{};
  final _labels = <Box, List<Box>>{};

  String of(Box box) {
    final chosen = box.acts && !box.presses;
    return called(box) ??
        _said((_labels[box] ?? const []).map((label) => _words(label, box))) ??
        (chosen ? null : _tidy(_words(box))) ??
        _tidy(
          box.word('title') ??
              box.word('placeholder') ??
              box.word('aria-placeholder'),
        ) ??
        _tidy(_words(box)) ??
        '';
  }

  String? called(Box box) => _linked(box.word('aria-labelledby')) ?? _own(box);

  String? _linked(String? ids) => ids == null
      ? null
      : _said([
          for (final id in ids.split(_space))
            if (_ids[id] case final by?)
              _own(by) ?? _shown(by)
            else if (id.isNotEmpty)
              _undrawn(_tree, id),
        ]);

  String? _own(Box box) =>
      _tidy(box.word('aria-label')) ?? _tidy(box.word('alt')) ?? titleOf(box);

  String? _said(Iterable<String?> parts) => _tidy(parts.nonNulls.join(' '));

  String? _tidy(String? words) {
    if (words == null || words.isEmpty) return null;
    final tidy = words.replaceAll(_space, ' ').trim();
    return tidy.isEmpty ? null : tidy;
  }

  String? _undrawn(Object? node, String id) {
    if (node is! Json) return null;
    if ((node['props'] as Json?)?['id'] == id) return _plain(node);
    return ((node['children'] as List?) ?? const [])
        .map((child) => _undrawn(child, id))
        .nonNulls
        .firstOrNull;
  }

  String _plain(Object? node) => node is! Json
      ? '$node'
      : [...?(node['children'] as List?)].map(_plain).join(' ');

  String _shown(Box box, [Box? field]) {
    if (identical(box, field) || box.ticks || box.kind == 'password') return '';
    if (box.tag == 'select') return labelOfChoice(box);
    if (box.isField) return '${box.props['value'] ?? ''}';
    return _own(box) ?? _words(box, field);
  }

  String _words(Box box, [Box? field]) {
    var holder = box;
    while (holder.flat) {
      holder = holder.parent!;
    }
    return [
      for (final child in holder.children)
        if (child.isText)
          _written(child, box, field)
        else if (child.within(box) && !child.shape && !unspoken(child, box))
          _shown(child, field),
    ].join(' ');
  }

  String _written(Box text, Box within, Box? field) => [
    for (final piece in text.pieces!)
      if (piece.host.within(within) && !unspoken(piece.host, within))
        if (piece.holds)
          _shown(piece.host, field)
        else if (piece.host.visible)
          piece.text,
  ].join();
}
