import 'package:flutter/foundation.dart';

const _limit = 10;

class RecentSearches extends ValueNotifier<List<String>> {
  RecentSearches() : super(const []);

  VoidCallback? save;
  VoidCallback? clear;
  var _forgotten = false;

  void remember(String typed) => _set([typed, ...value]);

  void forget() {
    _forgotten = true;
    value = const [];
    clear?.call();
  }

  void restore(List<String> saved) =>
      _set([...value, if (!_forgotten) ...saved]);

  void _set(List<String> searches) {
    final next = {
      for (final search in searches)
        if (search.trim() case final text when text.isNotEmpty) text,
    }.take(_limit).toList();
    if (listEquals(next, value)) return;
    value = next;
    save?.call();
  }
}
