import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

String _row(int count) => [
  '<div className="t">',
  for (var at = 0; at < count; at++) '<b className="b$at">x</b>',
  '</div>',
].join();

String _look(String how, {double wide = 100, String more = ''}) =>
    '.t { display: flex; overflow-x: auto; width: 200px; height: 60px; scroll-snap-type: x $how; } '
    '.t b { flex: 0 0 ${wide}px; height: 40px; scroll-snap-align: start; } $more';

void main() {
  final apps = LiveApps()..start();
  final mac = TargetPlatformVariant.only(.macOS);

  Future<void> settled(WidgetTester tester, LiveApp app) async {
    for (var beat = 0; beat < 12; beat++) {
      await tester.pump(const Duration(milliseconds: 60));
    }
    await app.rest();
  }

  for (final (how, wide, more, ends) in [
    ('mandatory', 100.0, '', {30: 0, 60: 100, 250: 200, 799: 800}),
    ('mandatory', 300.0, '', {60: 60, 140: 100, 230: 300, 310: 310}),
    ('proximity', 300.0, '', {160: 100, 200: 200, 230: 230, 234: 300}),
    ('none', 100.0, '', {30: 30}),
  ]) {
    testWidgets('a wheel comes to rest $how at $wide', variant: mac, (
      tester,
    ) async {
      for (final MapEntry(key: by, value: end) in ends.entries) {
        final app = await apps.open(
          tester,
          _row(10),
          css: how == 'none'
              ? _look('mandatory').replaceAll('x mandatory', 'none')
              : _look(how, wide: wide, more: more),
        );
        final mouse = TestPointer(1, .mouse)..hover(const Offset(20, 20));
        await tester.sendEventToBinding(mouse.scroll(Offset(by.toDouble(), 0)));
        await settled(tester, app);
        expect(app.box('t').scroll.dx, end, reason: '$by');
      }
    });
  }
}
