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
    await page.load(docs);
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
    await disposed.load(docs);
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
    await page.load(docs);
    expect((page.status.url, page.status.wished), (null, docs));
    engine.navigated(const BrowserStatus());
    expect((page.status.url, page.status.wished), (null, docs));
    engine.navigated(BrowserStatus(url: docs));
    expect((page.status.url, page.status.wished), (docs, null));
    await page.load(landed);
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
      await opened.load(Uri.parse('https://bank.dev/'));
      expect(opened.status.wished, isNull);
      expect(opened.status.url, Uri.parse('about:blank'));
      expect(shown.loads, [Uri.parse('https://bank.dev/')]);
      await opened.load(landed);
      expect(opened.status.wished, landed);
    },
  );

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
