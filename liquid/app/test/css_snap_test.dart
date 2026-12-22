import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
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
  final mac = TargetPlatformVariant.only(TargetPlatform.macOS);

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
        final mouse = TestPointer(1, PointerDeviceKind.mouse)
          ..hover(const Offset(20, 20));
        await tester.sendEventToBinding(mouse.scroll(Offset(by.toDouble(), 0)));
        await settled(tester, app);
        expect(app.box('t').scroll.dx, end, reason: '$by');
      }
    });
  }

  testWidgets('a throw lands ahead and passes no stop', variant: mac, (
    tester,
  ) async {
    Future<double> thrown(String more, double speed) async {
      final app = await apps.open(
        tester,
        _row(10),
        css: _look('mandatory', more: more),
      );
      await tester.flingFrom(
        const Offset(150, 20),
        const Offset(-40, 0),
        speed,
        deviceKind: PointerDeviceKind.touch,
      );
      await settled(tester, app);
      return app.box('t').scroll.dx;
    }

    expect(await thrown('', 60), 100);
    final far = await thrown('', 1500);
    expect((far > 200, far % 100), (true, 0));
    expect(await thrown('.t b { scroll-snap-stop: always; }', 1500), 100);
  });

  testWidgets('a held place follows what is put in before it', variant: mac, (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main><details><summary className="more">more</summary></details>${_row(10)}</main>',
      css: _look(
        'mandatory',
        more: 'details[open] + .t .b0 { flex-basis: 170px; }',
      ),
    );
    final mouse = TestPointer(1, PointerDeviceKind.mouse)
      ..hover(app.rect(app.box('b0')).center);
    await tester.sendEventToBinding(mouse.scroll(const Offset(290, 0)));
    await settled(tester, app);
    expect(app.box('t').scroll.dx, 300);
    await app.press('more');
    await settled(tester, app);
    expect(app.box('t').scroll.dx, 370);
  });

  testWidgets('scrollIntoView keeps margins and padding', variant: mac, (
    tester,
  ) async {
    Future<(double, double)> shown(String block, {bool smooth = false}) async {
      final app = await apps.open(
        tester,
        '<div className="t"><b>a</b><b className="b" onClick={(event) => event.currentTarget.scrollIntoView({ block: "$block" })}>b</b><b>c</b><b>d</b></div>',
        css:
            '.t { overflow: auto; width: 200px; height: 100px; scroll-padding: 10px; ${smooth ? 'scroll-behavior: smooth;' : ''} } .t b { display: block; height: 60px; scroll-margin: 7px; }',
      );
      await app.tapAt(const Offset(50, 80));
      await tester.pump(const Duration(milliseconds: 60));
      final early = app.box('t').scroll.dy;
      await settled(tester, app);
      return (early, app.box('t').scroll.dy);
    }

    expect(await shown('start'), (43, 43));
    expect(await shown('end'), (37, 37));
    expect(await shown('center'), (40, 40));
    expect(await shown('nearest'), (37, 37));
    final (early, end) = await shown('start', smooth: true);
    expect((early < 43, end), (true, 43));
  });
}
