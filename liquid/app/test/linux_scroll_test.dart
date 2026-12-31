import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/linux_scroll.dart';

class _Binding()
    extends AutomatedTestWidgetsFlutterBinding
    with LinuxTouchpadReach;

void main() {
  _Binding();

  Future<(double, double, double)> swipe(
    WidgetTester tester,
    ScrollBehavior? behavior, {
    double step = 10,
    bool select = false,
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
    for (var count = 1; count <= 10; count++) {
      await tester.sendEventToBinding(
        pad.panZoomUpdate(
          middle,
          pan: Offset(0, -step * count),
          timeStamp: Duration(milliseconds: 8 * count),
        ),
      );
      await tester.pump(const Duration(milliseconds: 8));
    }
    final held = scroll.offset;
    await tester.sendEventToBinding(
      pad.panZoomEnd(timeStamp: const Duration(milliseconds: 80)),
    );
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
    return (held, first - held, scroll.offset - held);
  }

  testWidgets('a fast display starts with its own frame interval', (
    tester,
  ) async {
    tester.view.display.refreshRate = 120;
    addTearDown(tester.view.display.resetRefreshRate);
    final (_, first, _) = await swipe(tester, const LiquidScrollBehavior());
    expect(first, closeTo(2830 / 120, 4));
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a selection stops a moving list under the pointer', (
    tester,
  ) async {
    final (_, first, total) = await swipe(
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
      final (held, first, glide) = await swipe(
        tester,
        const LiquidScrollBehavior(),
      );
      expect(held, closeTo(100 * linuxReach, 0.01));
      expect(first, closeTo(2830 / 60, 6));
      expect(glide, closeTo(1490, 60));
      await tester.pumpWidget(const SizedBox());
      final (_, _, hard) = await swipe(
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
