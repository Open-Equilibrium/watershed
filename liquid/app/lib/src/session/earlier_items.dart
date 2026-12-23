part of 'session_state.dart';

extension EarlierItems on ThreadSession {
  bool get isWhole => earlier.value == .none;

  bool get canLoadEarlier => switch (earlier.value) {
    .none || .full => false,
    .more || .loading || .failed => true,
  };

  bool get hasMessages =>
      !isWhole || items.value.any((item) => item.kind == .userMessage);

  Future<bool> loadEarlier() async {
    if (!canLoadEarlier) return false;
    final page = _page ??= Completer();
    unawaited(linked == null ? _readEarlier() : linked!.readEarlier());
    if (earlier.value == .loading) return page.future;
    _page = null;
    return false;
  }

  void _settleEarlier(BridgeEarlierTurns value) {
    final page = value == .loading ? null : _page;
    if (page != null) _page = null;
    earlier.value = value;
    page?.complete(value != .failed);
  }

  void _startsAt(String? cursor, int? place) {
    _cursor = cursor;
    _start = place;
    _late = null;
    _settleEarlier(cursor == null ? .none : .more);
    if (items.value.isEmpty) unawaited(_readEarlier());
  }

  Future<void> _readEarlier() async {
    final (session, cursor) = (_session, _cursor);
    if (session == null || cursor == null || _late != null) return;
    final late = _late = [];
    earlier.value = .loading;
    BridgeEarlierItems? page;
    try {
      page = await session.earlier(cursor);
    } on Object catch (_) {}
    if (!identical(_late, late)) return;
    _late = null;
    if (page == null) {
      _settleEarlier(.failed);
      return;
    }
    _place(page);
    for (final event in late) {
      if (event.sequence > page.sequence) _apply(event);
    }
    _settleEarlier(_cursor == null ? .none : .more);
  }

  void _place(BridgeEarlierItems page) {
    final views = [
      for (final read in page.transcript)
        if (!_byId.containsKey(read.item.id))
          _viewOf(read)..readAt = page.sequence,
    ];
    final later = {..._byId};
    _byId
      ..clear()
      ..addAll({for (final view in views) view.id: view})
      ..addAll(later);
    _log.addEarlier(views);
    _cursor = page.earlier;
    _start = page.start;
    _paged = true;
    items.value = _log.items;
  }

  bool _isUnread(BridgeEvent event) {
    final item = event.item;
    if (item == null || _byId.containsKey(item.id)) return false;
    final (place, start) = (event.place, _start);
    return event.kind != .itemStarted ||
        place != null && start != null && place < start;
  }

  Future<void> dropEarlier() async {
    final session = _session;
    if (session == null || !_paged) return;
    _paged = false;
    session.dropEarlier();
    await _reload();
  }
}
