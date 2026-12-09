import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_engine.dart';

import 'fake_browser.dart';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  final docs = Uri.parse('https://example.com/docs');
  final landed = Uri.parse('https://example.com/landed');

  setUp(() async {
    page = BrowserPage((report) => engine = FakeBrowserEngine(report));
    await page.load(docs);
  });

  tearDown(() => page.dispose());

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

  test('a load that fails ends loading', () async {
    await page.reload();
    engine.navigated(BrowserStatus(url: docs, loading: true));
    expect(page.status.loading, isTrue);
    engine.finished(BrowserStatus(url: docs));
    expect(page.status.loading, isFalse);
  });
}
