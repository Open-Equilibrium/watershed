import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_history.dart';
import 'package:liquid/src/browser/browser_pages.dart';

import 'fake_browser.dart';

void main() {
  late List<FakeBrowserEngine> engines;
  late BrowserPages pages;

  setUp(() {
    engines = [];
    pages = BrowserPages((report, _) {
      final engine = FakeBrowserEngine(report);
      engines.add(engine);
      return engine;
    });
  });

  tearDown(() => pages.dispose());

  test('the ninth page shown disposes the least recently shown one, which '
      'keeps its address and zoom for when it is shown again', () async {
    final first = pages.pageOf('t0');
    await first.load(Uri.parse('https://example.com/0'), person: true);
    await first.zoomIn();
    for (var i = 1; i < browserLivePages; i++) {
      pages.pageOf('t$i');
    }
    expect(engines.first.disposed, isFalse);

    pages.pageOf('t$browserLivePages');
    expect(engines.first.disposed, isTrue);

    final again = pages.pageOf('t0');
    expect(again, isNot(same(first)));
    expect(again.status.wished, Uri.parse('https://example.com/0'));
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

  test(
    'discarding a thread disposes its page and forgets its address',
    () async {
      final first = pages.pageOf('t0');
      await first.load(Uri.parse('https://example.com/0'), person: true);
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
      history.visit(
        Uri.parse('https://example.com/$index'),
        null,
        at,
        profile: 'default',
      );
    }
    history.visit(
      Uri.parse('https://example.com/3'),
      'Three',
      at,
      profile: 'default',
    );
    expect(history.recent('default'), hasLength(browserRecentShown));
    expect(history.recent('default').first.title, 'Three');
    expect(history.length, browserHistoryMax);
    expect(pages.historyOf('host|/b').recent('default'), isEmpty);
    expect(pages.historyOf('host|/a'), same(history));
  });

  test(
    'a new page starts with the chosen size, zoom and look, a parked one keeps '
    'its own',
    () async {
      var defaults = const BrowserDefaults(
        zoom: 1.5,
        viewport: (width: 800, height: 600, preset: null, aspectRatio: null),
        appearance: BrowserAppearance.dark,
      );
      final pages = BrowserPages((report, _) {
        final engine = FakeBrowserEngine(report);
        engines.add(engine);
        return engine;
      }, defaults: () => defaults);
      addTearDown(pages.dispose);
      final first = pages.pageOf('t0');
      expect(first.zoom, 1.5);
      expect(first.viewport?.width, 800);
      await first.load(Uri.parse('https://example.com/0'), person: true);
      engines.single.report(
        BrowserStatus(url: Uri.parse('https://example.com/0')),
        finished: true,
      );
      expect(engines.single.zooms, [1.5]);
      expect(engines.single.appearances, [BrowserAppearance.dark]);
      first.setViewport(null);
      await first.setAppearance(BrowserAppearance.system);
      await first.resetZoom();

      defaults = const BrowserDefaults(zoom: 2);
      for (var i = 1; i <= browserLivePages; i++) {
        expect(pages.pageOf('t$i').zoom, 2);
      }
      expect(pages.pageOf('t0').zoom, 1);
      expect(pages.pageOf('t0').viewport, isNull);
      expect(pages.pageOf('t0').appearance, BrowserAppearance.system);
    },
  );

  test('a page that cannot be muted is not shown as muted', () async {
    final page = pages.pageOf('t0');
    final failures = <String>[];
    page.failures.listen(failures.add);
    final told = <bool>[];
    page.addListener(() => told.add(page.muted));
    engines.single.muteError = StateError('This macOS cannot mute a page.');
    await page.setMuted(true);
    await pumpEventQueue();
    expect(
      (page.muted, page.memo.muted, pages.muted('t0')),
      (false, false, false),
    );
    expect(told.last, isFalse);
    expect(failures.single, contains('Could not mute the tab'));

    await Future.wait([page.setMuted(true), page.setMuted(false)]);
    expect(page.muted, isFalse);

    engines.single.muteError = null;
    await page.setMuted(true);
    expect(page.muted, isTrue);
  });

  test('a muted page stays muted when it is shown again', () async {
    final first = pages.pageOf('t0');
    await first.load(Uri.parse('https://example.com/0'), person: true);
    engines.single.sound(on: true);
    await pumpEventQueue();
    expect(pages.audible('t0'), isTrue);
    await first.setMuted(true);
    expect(engines.single.mutes, [true]);
    expect(pages.muted('t0'), isTrue);

    for (var i = 1; i <= browserLivePages; i++) {
      pages.pageOf('t$i');
    }
    expect((pages.audible('t0'), pages.muted('t0')), (false, true));
    expect(pages.pageOf('t0').muted, isTrue);
    expect(engines.last.mutes, [true]);
  });
}
