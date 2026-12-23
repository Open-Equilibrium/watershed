import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_failure.dart';
import 'package:liquid/src/browser/browser_webkit.dart';
import 'package:liquid/src/shortcuts/keymap.dart';

import 'fake_browser.dart';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  late List<String> failures;
  final docs = Uri.parse('https://example.com/docs');
  final landed = Uri.parse('https://example.com/landed');

  setUp(() async {
    page = BrowserPage((report, _) => engine = FakeBrowserEngine(report));
    await page.load(docs, person: true);
    failures = [];
    page.failures.listen(failures.add);
  });

  tearDown(() => page.dispose());

  test('a failed find is reported, and shows no match', () async {
    engine.findError = StateError('no document');
    await page.search('needle');
    await pumpEventQueue();
    expect(page.found, isNull);
    expect(failures.single, startsWith('Could not find on the page'));
  });

  test(
    'a pick that cannot start leaves pick mode off and reports why',
    () async {
      engine.pickError = StateError('no document');
      await page.startPick(testPalette);
      await pumpEventQueue();
      expect(page.picking, isFalse);
      expect(failures.single, startsWith('Could not start annotating'));
    },
  );

  test('a pick that fails after its page is disposed ends quietly', () async {
    late FakeBrowserEngine shown;
    final disposed = BrowserPage(
      (report, _) => shown = FakeBrowserEngine(report),
    );
    await disposed.load(docs, person: true);
    shown.pickError = StateError('no document');
    final start = disposed.startPick(testPalette);
    disposed.dispose();
    await expectLater(start, completes);
  });

  test('a find result is read only as two non-negative counts', () {
    expect(browserFindOf('[2,3]').active, 2);
    expect(browserFindOf('[2,3]').matches, 3);
    for (final result in [
      '[-1,3]',
      '[1]',
      '[1,2,3]',
      '["1",3]',
      '[1.5,3]',
      'null',
      'not json',
    ]) {
      expect(browserFindOf(result).matches, 0, reason: result);
      expect(browserFindOf(result).active, 0, reason: result);
    }
  });

  test('the page keys script answers each browser key the keymap binds', () {
    for (final (fixed, message) in [
      (Fixed.browserZoomIn, 'zoom-in'),
      (Fixed.browserZoomOut, 'zoom-out'),
      (Fixed.browserResetZoom, 'reset-zoom'),
      (Fixed.browserFind, 'find'),
      (Fixed.browserReload, 'reload'),
    ]) {
      for (final keys in fixed.keys) {
        final char = keys.shift ? '+' : keys.key.keyLabel.toLowerCase();
        expect(shortcutScript, contains("'$char'"), reason: fixed.name);
        expect(shortcutScript, contains("'$message'"), reason: fixed.name);
      }
    }
  });

  test('a shortcut message longer than its names is ignored', () {
    expect(browserShortcutOf('zoom-in'), BrowserShortcut.zoomIn);
    expect(browserShortcutOf('zoom-in${' ' * 10}'), isNull);
  });

  test('a redirect keeps the zoom and find of the page it lands on', () async {
    await page.zoomIn();
    await page.search('needle');
    engine.navigated(BrowserStatus(url: landed));
    final zooms = engine.zooms.length;
    final finds = engine.finds.length;
    engine.finished(BrowserStatus(url: landed));
    expect(engine.zooms, hasLength(zooms + 1));
    expect(engine.finds, hasLength(finds + 1));
  });

  test('an address is the page’s own only once WebKit has it', () async {
    late FakeBrowserEngine engine;
    final page = BrowserPage((report, _) => engine = FakeBrowserEngine(report));
    addTearDown(page.dispose);
    engine.commits = false;
    await page.load(docs, person: true);
    expect((page.status.url, page.status.wished), (null, docs));
    engine.navigated(const BrowserStatus());
    expect((page.status.url, page.status.wished), (null, docs));
    engine.navigated(BrowserStatus(url: docs));
    expect((page.status.url, page.status.wished), (docs, null));
    await page.load(landed, person: true);
    expect((page.status.url, page.status.wished), (docs, landed));
    engine.navigated(BrowserStatus(url: docs));
    expect(page.status.wished, isNull);
    expect(page.memo.url, docs);
  });

  test(
    'a page another page opened never wishes for an address itself',
    () async {
      late FakeBrowserEngine shown;
      final opened = BrowserPage(
        (report, _) => shown = FakeBrowserEngine(report),
      );
      addTearDown(opened.dispose);
      shown.commits = false;
      opened.openFor(engine.popup('https://bank.dev/'), page);
      expect(opened.unloadedUrl, Uri.parse('https://bank.dev/'));
      await opened.load(Uri.parse('https://bank.dev/'), person: false);
      expect(opened.status.wished, isNull);
      expect(opened.status.url, Uri.parse('about:blank'));
      expect(shown.loads, [Uri.parse('https://bank.dev/')]);
      expect(shown.byPerson, [false]);
      await opened.load(landed, person: true);
      expect(opened.status.wished, landed);
      expect(shown.byPerson, [false, true]);
    },
  );

  test('a page another page opened keeps its limit wherever it is made '
      'again', () async {
    for (final (port, reach) in [(5173, (port: 5173)), (null, (port: null))]) {
      final from = FakeBrowserEngine((_, {finished = false}) {});
      final popup = from.popup('https://a.dev/', relayPort: port)
        ..remote = true;
      late FakeBrowserEngine made;
      BrowserPage opened() {
        final opened = BrowserPage(
          (report, _) => made = FakeBrowserEngine(report),
        );
        addTearDown(opened.dispose);
        return opened;
      }

      final first = opened()..openFor(popup, page);
      expect(first.memo.reach, reach);
      made.reach = reach;
      await first.load(docs, person: false);
      await pumpEventQueue();
      expect(first.memo, (
        url: docs,
        zoom: 1.0,
        viewport: null,
        appearance: BrowserAppearance.system,
        muted: false,
        profile: 'default',
        reach: reach,
      ));
      final revived = opened()..restore(first.memo);
      expect((made.reach, revived.memo.reach), (reach, reach));
      await revived.load(docs, person: false);
      expect(revived.memo.reach, reach);
      final copy = opened()
        ..openWhenShown(
          docs,
          mayRelay: false,
          reach: first.status.addressReach,
        );
      expect((made.reach, copy.memo.reach), (reach, reach));
    }
    final own = engine.popup('https://a.dev/');
    final local = BrowserPage((report, _) => FakeBrowserEngine(report))
      ..openFor(own, page);
    addTearDown(local.dispose);
    expect(local.memo.reach, isNull);
  });

  test('a page is kept and copied with the port of the address it shows, '
      'wherever its load stands', () async {
    final typed = Uri.parse('http://localhost:9200/');
    late FakeBrowserEngine made;
    BrowserPage opened(BrowserReach reach) {
      final opened = BrowserPage(
        (report, _) => made = FakeBrowserEngine(report)..commits = false,
      )..openWhenShown(landed, mayRelay: false, reach: reach);
      addTearDown(opened.dispose);
      return opened;
    }

    for (final (at, address, own, brought) in [
      (docs, typed, (port: null), (port: 9200)),
      (docs, landed, (port: 3000), (port: null)),
      (docs, typed, null, null),
    ]) {
      final limited = opened(own);
      expect((limited.memo.url, limited.memo.reach), (landed, own));
      void shows(Uri url, BrowserReach reach, String when) => expect(
        (limited.memo.url, limited.memo.reach, limited.status.addressReach),
        (url, reach, reach),
        reason: when,
      );

      await limited.load(at, person: false);
      made.navigated(BrowserStatus(url: at));
      shows(at, own, 'its own page');
      limited.wish(address);
      shows(address, brought, 'before the relay is there');
      await limited.load(address, person: true);
      shows(address, brought, 'before the engine answers');
      made.navigated(
        BrowserStatus(
          url: at,
          wished: address,
          wishedReach: brought,
          loading: true,
        ),
      );
      shows(address, brought, 'while it loads');
      made.failed(address, code: -1004, wishedReach: brought);
      shows(address, brought, 'after it failed');
      made.navigated(BrowserStatus(url: at));
      shows(at, own, 'back on the page');

      final fresh = opened(own);
      await fresh.load(address, person: true);
      made.navigated(const BrowserStatus());
      expect((fresh.memo.url, fresh.memo.reach), (address, brought));
    }
  });

  test('a load that fails ends loading', () async {
    await page.reload();
    engine.navigated(BrowserStatus(url: docs, loading: true));
    expect(page.status.loading, isTrue);
    engine.finished(BrowserStatus(url: docs));
    expect(page.status.loading, isFalse);
  });

  test('a cancelled or handed-off load is no failure, and an unknown one '
      'keeps WebKit\'s words', () {
    expect(browserFailureOf(-999, 'cancelled'), isNull);
    expect(browserFailureOf(102, 'Frame load interrupted'), isNull);
    final unknown = browserFailureOf(-1100, 'The file does not exist.')!;
    expect(
      (unknown.name, unknown.reason),
      ('ERR_1100', 'The file does not exist.'),
    );
    expect(browserFailureOf(-1, '')!.reason, 'Network error');
  });
}
