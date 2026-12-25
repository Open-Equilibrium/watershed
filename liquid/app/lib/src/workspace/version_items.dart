import '../format.dart';
import '../rust/api/versions.dart';
import '../rust/api/workspace.dart';
import 'section/section_model.dart' show listNumbers;

const _closedFrom = 4;

sealed class const VersionItem({final int? step});

class const VersionHead({super.step}) extends VersionItem;

class const VersionFields({super.step}) extends VersionItem;

class const VersionParts(final int at, final int length, {super.step})
    extends VersionItem {
  Iterable<int> get all => .generate(length, (index) => at + index);
}

class const ClosedParts(final int at, final int length, final String label)
    extends VersionItem;

class VersionItems(final BridgeVersionChanges changes) {
  final _open = <int>{};

  late final List<BridgeVersionPart> parts = changes.parts;

  late final List<int> _numbers = _numbered((part) => part.change != .removed);
  late final List<int> _numbersBefore = _numbered(
    (part) => part.change != .added,
  );

  late List<VersionItem> items = _items();

  late final int steps = items.where((item) => item.step != null).length;

  bool get titleChanged => changes.title.any((piece) => piece.change != .same);

  void open(ClosedParts closed) {
    _open.add(closed.at);
    items = _items();
  }

  int numberOf(int at) =>
      parts[at].change == .removed ? _numbersBefore[at] : _numbers[at];

  List<int> _numbered(bool Function(BridgeVersionPart part) stands) {
    (BridgeTextStyle, int) shown(BridgeVersionPart part) =>
        switch (part.paragraph) {
          final paragraph? => (paragraph.style, paragraph.indent),
          null => (.paragraph, 0),
        };
    final numbers = listNumbers(parts.where(stands).map(shown)).iterator;
    return [
      for (final part in parts)
        if (stands(part) && numbers.moveNext()) numbers.current else 0,
    ];
  }

  static bool _same(BridgeVersionPart part) =>
      part.change == .same && part.moved == null;

  static bool _blank(BridgeVersionPart part) =>
      part.paragraph?.pieces.every((piece) => piece.text.isEmpty) ?? false;

  List<VersionItem> _items() {
    final items = <VersionItem>[];
    var step = 0;
    items.add(
      VersionHead(
        step: titleChanged || changes.notes.isNotEmpty ? step++ : null,
      ),
    );
    if (changes.fields.isNotEmpty) items.add(VersionFields(step: step++));
    for (var at = 0; at < parts.length;) {
      var end = at + 1;
      if (!_same(parts[at])) {
        while (end < parts.length && parts[end].joined) {
          end++;
        }
        items.add(VersionParts(at, end - at, step: step++));
      } else {
        while (end < parts.length && _same(parts[end])) {
          end++;
        }
        _addSame(items, at, end);
      }
      at = end;
    }
    return items;
  }

  void _addSame(List<VersionItem> items, int start, int end) {
    void all(int from, int to) {
      for (var at = from; at < to; at++) {
        items.add(VersionParts(at, 1));
      }
    }

    final first = start + 1;
    final last = end == parts.length ? end : end - 1;
    if (end - start < _closedFrom || _open.contains(first)) {
      return all(start, end);
    }
    final label = _label(first, last);
    if (label.isEmpty) return all(start, end);
    all(start, first);
    items.add(ClosedParts(first, last - first, 'Show $label'));
    all(last, end);
  }

  String _label(int from, int to) {
    var (paragraphs, tables, charts, others) = (0, 0, 0, 0);
    for (final part in parts.getRange(from, to)) {
      switch (part.block?.view.kind) {
        case null:
          if (!_blank(part)) paragraphs++;
        case .database:
          tables++;
        case .chart:
          charts++;
        default:
          others++;
      }
    }
    final kinds = [
      (paragraphs, 'paragraph'),
      (tables, 'Table'),
      (charts, 'Chart'),
      (others, tables + charts > 0 ? 'other Block' : 'Block'),
    ].where((kind) => kind.$1 > 0);
    return [
      for (final (at, (count, noun)) in kinds.indexed)
        counted(count, at == 0 ? 'unchanged $noun' : noun),
    ].join(', ');
  }
}
