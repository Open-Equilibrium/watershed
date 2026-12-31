import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/linux_scroll.dart';

class _Binding()
    extends AutomatedTestWidgetsFlutterBinding
    with LinuxTouchpadReach;

void main() {
  _Binding();

  Future<(double, double, double, double)> swipe(
    WidgetTester tester,
    ScrollBehavior? behavior, {
    double step = 10,
    bool select = false,
    Duration interval = const Duration(milliseconds: 8),
  }) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      MaterialApp(
        scrollBehavior: behavior,
        home: ListView.builder(
          controller: scroll,
          itemExtent: 100,
          itemBuilder: (_, index) => Text('$index'),
        ),
      ),
    );
    final pad = TestPointer(1, PointerDeviceKind.trackpad);
    const middle = Offset(400, 300);
    await tester.sendEventToBinding(pad.panZoomStart(middle));
    var before = 0.0;
    for (var count = 1; count <= 10; count++) {
      before = scroll.offset;
      await tester.sendEventToBinding(
        pad.panZoomUpdate(
          middle,
          pan: Offset(0, -step * count),
          timeStamp: interval * count,
        ),
      );
      await tester.pump(interval);
    }
    final held = scroll.offset;
    await tester.sendEventToBinding(pad.panZoomEnd(timeStamp: interval * 10));
    await tester.pump();
    final first = scroll.offset;
    if (select) {
      final mouse = TestPointer(2, PointerDeviceKind.mouse);
      await tester.sendEventToBinding(mouse.down(middle));
      await tester.sendEventToBinding(mouse.move(middle + const Offset(80, 0)));
      await tester.pumpAndSettle();
      await tester.sendEventToBinding(mouse.up());
    }
    await tester.pumpAndSettle();
    return (held, first - held, scroll.offset - held, held - before);
  }

  testWidgets('flicks keep their speed at lift and glide farther with speed', (
    tester,
  ) async {
    tester.view.display.refreshRate = 60;
    addTearDown(tester.view.display.resetRefreshRate);
    final glides = <double>[];
    final ratios = <double>[];
    for (final pixels in [47.0, 94.0, 404.0]) {
      await tester.pumpWidget(const SizedBox());
      final (_, first, glide, last) = await swipe(
        tester,
        const LiquidScrollBehavior(),
        step: pixels / linuxReach,
        interval: const Duration(microseconds: 16667),
      );
      expect(last, closeTo(pixels, 0.01));
      ratios.add(first / last);
      glides.add(glide);
    }
    expect(ratios, everyElement(inInclusiveRange(0.8, 1.2)));
    expect(glides[1], greaterThan(glides.first));
    expect(glides.last, greaterThan(glides[1]));
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a fast display starts with its own frame interval', (
    tester,
  ) async {
    tester.view.display.refreshRate = 120;
    addTearDown(tester.view.display.resetRefreshRate);
    final (_, first, _, _) = await swipe(tester, const LiquidScrollBehavior());
    expect(first, closeTo(2830 / 120, 4));
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a selection stops a moving list under the pointer', (
    tester,
  ) async {
    final (_, first, total, _) = await swipe(
      tester,
      const LiquidScrollBehavior(),
      select: true,
    );
    expect(total, first);
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a pinch keeps its focal motion and scale', (tester) async {
    PointerPanZoomUpdateEvent? seen;
    await tester.pumpWidget(
      Listener(
        behavior: HitTestBehavior.opaque,
        onPointerPanZoomUpdate: (event) => seen = event,
      ),
    );
    final pad = TestPointer(1, PointerDeviceKind.trackpad);
    const at = Offset(200, 200);
    const by = Offset(5, 6);
    await tester.sendEventToBinding(pad.panZoomStart(at));
    await tester.sendEventToBinding(pad.panZoomUpdate(at, pan: by, scale: 1.2));
    await tester.sendEventToBinding(pad.panZoomEnd());
    expect((seen!.pan, seen!.panDelta, seen!.scale), (by, by, 1.2));
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets(
    'on Linux a touchpad moves a Page as far as in Chromium and the glide '
    'starts with the lift',
    (tester) async {
      final (held, first, glide, _) = await swipe(
        tester,
        const LiquidScrollBehavior(),
      );
      expect(held, closeTo(100 * linuxReach, 0.01));
      expect(first, closeTo(2830 / 60, 6));
      expect(glide, closeTo(1490, 60));
      await tester.pumpWidget(const SizedBox());
      final (_, _, hard, _) = await swipe(
        tester,
        const LiquidScrollBehavior(),
        step: 40,
      );
      expect(hard, closeTo(3320, 60));
    },
    variant: TargetPlatformVariant.only(.linux),
  );

  testWidgets('elsewhere touchpad scrolling stays the platform\'s own', (
    tester,
  ) async {
    final own = await swipe(tester, null);
    await tester.pumpWidget(const SizedBox());
    expect(await swipe(tester, const LiquidScrollBehavior()), own);
    expect(own.$1, inInclusiveRange(80, 100));
  }, variant: const TargetPlatformVariant({.macOS, .windows, .android}));
}
