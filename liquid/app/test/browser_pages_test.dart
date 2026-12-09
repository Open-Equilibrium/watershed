import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_history.dart';
import 'package:liquid/src/browser/browser_pages.dart';

import 'fake_browser.dart';

void main() {
  late List<FakeBrowserEngine> engines;
  late BrowserPages pages;

  setUp(() {
    engines = [];
    pages = BrowserPages((report) {
      final engine = FakeBrowserEngine(report);
      engines.add(engine);
      return engine;
    });
  });

  tearDown(() => pages.disposeAll());

  test('the ninth page shown disposes the least recently shown one, which '
      'keeps its address and zoom for when it is shown again', () async {
    final first = pages.pageOf('t0');
    await first.load(Uri.parse('https://example.com/0'));
    await first.zoomIn();
    for (var i = 1; i < browserLivePages; i++) {
      pages.pageOf('t$i');
    }
    expect(engines.first.disposed, isFalse);

    pages.pageOf('t$browserLivePages');
    expect(engines.first.disposed, isTrue);

    final again = pages.pageOf('t0');
    expect(again, isNot(same(first)));
    expect(again.status.url, Uri.parse('https://example.com/0'));
    expect(again.zoom, 1.1);
    expect(engines.last.loads, isEmpty);
  });

  test('a parked page keeps its device viewport', () {
    final first = pages.pageOf('t0');
    first.setViewport((
      width: 400,
      height: 700,
      preset: null,
      aspectRatio: 4 / 7,
    ));
    for (var i = 1; i <= browserLivePages; i++) {
      pages.pageOf('t$i');
    }
    expect(pages.pageOf('t0').viewport, (
      width: 400,
      height: 700,
      preset: null,
      aspectRatio: 4 / 7,
    ));
  });

  test('a page shown again is evicted last', () {
    final kept = pages.pageOf('t0');
    for (var i = 1; i < browserLivePages; i++) {
      pages.pageOf('t$i');
    }
    expect(pages.pageOf('t0'), same(kept));
    pages.pageOf('t$browserLivePages');
    expect(engines.first.disposed, isFalse);
    expect(engines[1].disposed, isTrue);
  });

  test('a draft\'s page moves to the thread the draft starts', () {
    final draft = pages.pageOf(null);
    pages.move(null, 'thread-1');
    expect(pages.pageOf('thread-1'), same(draft));
  });

  test(
    'discarding a thread disposes its page and forgets its address',
    () async {
      final first = pages.pageOf('t0');
      await first.load(Uri.parse('https://example.com/0'));
      pages.discard('t0');
      expect(engines.first.disposed, isTrue);
      expect(pages.pageOf('t0').status.url, isNull);
      expect(engines.last.loads, isEmpty);
    },
  );

  test('each project keeps its own recently used pages, the latest first, '
      'up to T3\'s 50, of which the Browser shows 8', () {
    final history = pages.historyOf('host|/a');
    final at = DateTime(2026);
    for (var index = 0; index < browserHistoryMax + 1; index++) {
      history.visit(Uri.parse('https://example.com/$index'), null, at);
    }
    history.visit(Uri.parse('https://example.com/3'), 'Three', at);
    expect(history.recent, hasLength(browserRecentShown));
    expect(history.recent.first.title, 'Three');
    expect(history.length, browserHistoryMax);
    expect(pages.historyOf('host|/b').recent, isEmpty);
    expect(pages.historyOf('host|/a'), same(history));
  });
}
