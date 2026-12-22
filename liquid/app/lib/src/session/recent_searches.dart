import 'package:flutter/foundation.dart';

const _limit = 10;

class RecentSearches extends ValueNotifier<List<String>> {
  RecentSearches() : super(const []);

  void remember(String typed) {
    final search = typed.trim();
    if (search.isEmpty) return;
    value = [
      search,
      for (final known in value)
        if (known != search) known,
    ].take(_limit).toList();
  }

  void forget() => value = const [];
}
