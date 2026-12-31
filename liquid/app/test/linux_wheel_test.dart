import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/linux_wheel.dart';

class _Binding()
    extends AutomatedTestWidgetsFlutterBinding
    with LinuxWheelGlide;

void main() {
  _Binding();

  Future<List<double>> turn(WidgetTester tester, List<double> notches) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(
      MaterialApp(
        home: ListView.builder(
          controller: scroll,
          itemExtent: 100,
          itemBuilder: (_, index) => Text('$index'),
        ),
      ),
    );
    final wheel = TestPointer(1, PointerDeviceKind.mouse)
      ..hover(const Offset(400, 300));
    for (final notch in notches) {
      await tester.sendEventToBinding(wheel.scroll(Offset(0, notch)));
    }
    final seen = [scroll.offset];
    for (var frame = 0; frame < 20; frame++) {
      await tester.pump(const Duration(milliseconds: 16));
      seen.add(scroll.offset);
    }
    return seen;
  }

  testWidgets('a selection or zoom cannot inherit a wheel step', (
    tester,
  ) async {
    final received = <Offset>[];
    await tester.pumpWidget(
      Listener(
        behavior: HitTestBehavior.opaque,
        onPointerSignal: (event) {
          if (event is PointerScrollEvent) received.add(event.scrollDelta);
        },
      ),
    );
    final wheel = TestPointer(1, PointerDeviceKind.mouse)
      ..hover(const Offset(400, 300));
    const delta = Offset(0, 80);
    await tester.sendEventToBinding(wheel.scroll(delta));
    await tester.sendEventToBinding(wheel.down(const Offset(400, 300)));
    await tester.pumpAndSettle();
    expect(received, hasLength(1));
    await tester.sendEventToBinding(wheel.up());
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendEventToBinding(wheel.scroll(delta));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(received.last, delta);
    expect(received, hasLength(2));
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('letting go of Shift does not spill into the outer list', (
    tester,
  ) async {
    final outer = ScrollController();
    final inner = ScrollController();
    addTearDown(outer.dispose);
    addTearDown(inner.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: ListView(
          controller: outer,
          children: [
            SizedBox(
              height: 400,
              child: ListView(
                controller: inner,
                scrollDirection: Axis.horizontal,
                children: const [SizedBox(width: 2000)],
              ),
            ),
            const SizedBox(height: 2000),
          ],
        ),
      ),
    );
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    final wheel = TestPointer(1, PointerDeviceKind.mouse)
      ..hover(const Offset(400, 300));
    await tester.sendEventToBinding(wheel.scroll(const Offset(0, 80)));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
    expect(inner.offset, greaterThan(0));
    expect(outer.offset, 0);
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets(
    'on Linux a wheel step is as long as in Chromium and spread over several '
    'pictures',
    (tester) async {
      final seen = await turn(tester, [80]);
      expect(seen.first, 30);
      expect(seen[8], inExclusiveRange(105, 120));
      expect(seen.last, closeTo(120, 0.001));
      expect((await turn(tester, [80, 80, -80])).last, closeTo(120, 0.001));
    },
    variant: TargetPlatformVariant.only(.linux),
  );

  testWidgets(
    'elsewhere a wheel step moves at once',
    (tester) async => expect((await turn(tester, [80])).first, 80),
    variant: const TargetPlatformVariant({.macOS, .windows, .android}),
  );
}
