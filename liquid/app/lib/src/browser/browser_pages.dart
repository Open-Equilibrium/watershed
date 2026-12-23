import 'package:flutter/foundation.dart';

import 'browser_address.dart';
import 'browser_defaults.dart';
import 'browser_engine.dart';
import 'browser_history.dart';
import 'browser_profiles.dart';

const browserLivePages = 8;

typedef BrowserTitle = ({String text, bool address});

class BrowserPages extends ChangeNotifier {
  BrowserPages(
    this._create, {
    BrowserHistories? histories,
    this._defaults,
    this._onRequest,
  }) : _histories = histories ?? BrowserHistories();

  final BrowserEngineFactory _create;
  final BrowserDefaults Function()? _defaults;
  final void Function(String page, BrowserRequest request)? _onRequest;
  final _titles = <String, BrowserTitle>{};
  final _audible = <String>{};
  final _live = <String, BrowserPage>{};
  final _memos = <String, BrowserMemo>{};
  final _asking = <String>{};
  final BrowserHistories _histories;

  BrowserHistory historyOf(String project) => _histories.of(project);

  BrowserPage pageOf(
    String thread, {
    BrowserPopupEngine? made,
    String? profile,
  }) {
    final page = _live.remove(thread) ?? _revive(thread, made, profile);
    _live[thread] = page;
    while (_live.length > browserLivePages) {
      final oldest = _live.keys.first;
      final evicted = _live.remove(oldest)!;
      _memos[oldest] = evicted.memo;
      _audible.remove(oldest);
      _asking.remove(oldest);
      evicted.dispose();
    }
    return page;
  }

  bool asks(String page) => _asking.contains(page);

  int windowsOf(String page) => _live[page]?.windows ?? 0;

  bool keeps(String page) =>
      _memos[page]?.profile != BrowserProfile.incognito.id;

  BrowserMemo? memoOf(String page) => _memos[page];

  void park(String page, BrowserMemo memo) {
    _memos[page] = memo;
    _titles[page] = _titleOf(null, memo.url);
  }

  bool audible(String page) => _audible.contains(page);

  bool muted(String page) => _memos[page]?.muted ?? false;

  BrowserTitle titleOf(String page) =>
      _titles[page] ?? (text: 'Browser', address: false);

  static BrowserTitle _titleOf(String? title, Uri? url) =>
      title != null && title.isNotEmpty
      ? (text: title, address: false)
      : url == null || url.host.isEmpty
      ? (text: 'Browser', address: false)
      : (text: browserHostOf(url), address: true);

  void discard(String thread) {
    _live.remove(thread)?.dispose();
    _memos.remove(thread);
    _titles.remove(thread);
    _audible.remove(thread);
    _asking.remove(thread);
  }

  @override
  void dispose() {
    for (final page in _live.values) {
      page.dispose();
    }
    _live.clear();
    _memos.clear();
    super.dispose();
  }

  BrowserPage _revive(
    String thread,
    BrowserPopupEngine? made,
    String? profile,
  ) {
    final memo = _memos[thread];
    final defaults = _defaults?.call() ?? const BrowserDefaults();
    final page = BrowserPage(
      made == null ? _create : (report, _) => made(report),
      zoom: defaults.zoom,
      viewport: defaults.viewport,
      appearance: defaults.appearance,
      profile: memo?.profile ?? profile ?? defaults.profiles.start,
    );
    if (memo != null) page.restore(memo);
    _memos[thread] = page.memo;
    page.requests.listen((request) => _onRequest?.call(thread, request));
    page.addListener(() {
      final title = _titleOf(page.status.title, page.covered);
      final memo = page.memo;
      final asks = page.dialog != null;
      if (_titles[thread] == title &&
          _memos[thread] == memo &&
          _audible.contains(thread) == page.audible &&
          asks == this.asks(thread)) {
        return;
      }
      asks ? _asking.add(thread) : _asking.remove(thread);
      _titles[thread] = title;
      _memos[thread] = memo;
      page.audible ? _audible.add(thread) : _audible.remove(thread);
      notifyListeners();
    });
    return page;
  }
}
