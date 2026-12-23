import 'dart:collection';

import '../rust/api/thread.dart';
import 'chat_items.dart';

class Joined<T>(Iterable<List<T>> parts) extends ListBase<T> {
  this : parts = List.unmodifiable(parts) {
    var at = 0;
    for (final part in this.parts) {
      _starts.add(at);
      at += part.length;
    }
    _length = at;
  }

  final List<List<T>> parts;
  final _starts = <int>[];
  late final int _length;

  @override
  int get length => _length;

  @override
  set length(int _) => throw UnsupportedError('A joined list does not change');

  int startOf(int part) => _starts[part];

  int partAt(int index) {
    RangeError.checkValidIndex(index, this);
    var low = 0;
    var high = _starts.length;
    while (high - low > 1) {
      final middle = (low + high) >> 1;
      if (_starts[middle] <= index) {
        low = middle;
      } else {
        high = middle;
      }
    }
    return low;
  }

  @override
  T operator [](int index) {
    final part = partAt(index);
    return parts[part][index - _starts[part]];
  }

  @override
  void operator []=(int _, T _) =>
      throw UnsupportedError('A joined list does not change');

  @override
  Iterator<T> get iterator => parts.expand((part) => part).iterator;
}

class ChatLog([
  Iterable<ItemView> views = const [],
  List<BridgeTurn> turns = const [],
]) {
  this {
    _keepEnds(turns);
    for (final view in views) {
      _append(view);
    }
    _spans.forEach(_showEnds);
  }

  final _spans = <_Span>[];
  var _ends = const <int, BridgeTurn>{};

  Joined<ItemView> get items => Joined(_spans.map((span) => span.shown));

  void add(ItemView view) => _showEnds(_append(view));

  void addEarlier(List<ItemView> views) {
    final later = [..._spans];
    _spans.clear();
    final changed = {for (final view in views) _append(view)};
    final known = {for (final view in views) view.turn};
    for (final span in later) {
      if (span.turns.any(known.contains)) {
        changed.addAll(span.views.map(_append));
      } else {
        _spans.add(span);
      }
      known.addAll(span.turns);
    }
    _spans.where(changed.contains).forEach(_showEnds);
  }

  void touch(ItemView view) {
    final span = _spans.lastWhere((span) => span.turns.contains(view.turn));
    span.shown = [...span.shown];
  }

  void showTurns(List<BridgeTurn> turns) {
    final before = _ends;
    _keepEnds(turns);
    _spans
        .where((span) => span.turns.any((turn) => before[turn] != _ends[turn]))
        .forEach(_showEnds);
  }

  void _keepEnds(List<BridgeTurn> turns) => _ends = {
    for (final turn in turns)
      if (turn.checkpoint) turn.number: turn,
  };

  _Span _append(ItemView view) {
    final known = _spans.lastIndexWhere(
      (span) => span.turns.contains(view.turn),
    );
    if (known < 0) {
      _spans.add(_Span());
    } else if (known < _spans.length - 1) {
      final later = _spans.sublist(known + 1);
      _spans.length = known + 1;
      for (final span in later) {
        _spans.last.views.addAll(span.views);
        _spans.last.turns.addAll(span.turns);
      }
    }
    return _spans.last
      ..views.add(view)
      ..turns.add(view.turn);
  }

  void _showEnds(_Span span) {
    final last = {
      for (final (index, view) in span.views.indexed) view.turn: index,
    };
    span.shown = [
      for (final (index, view) in span.views.indexed) ...[
        view,
        if (last[view.turn] == index)
          if (_ends[view.turn] case final end?)
            ItemView(
              id: -end.number,
              kind: .assistantMessage,
              turn: end.number,
              turnEnd: end,
            ),
      ],
    ];
  }
}

class _Span() {
  final views = <ItemView>[];
  final turns = <int>{};
  List<ItemView> shown = const [];
}
