import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/light_seam.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'seam_kit.dart';

final _theme = liquidTheme(.light);

class _Device() {
  String? kept;
  var writes = 0;

  Future<SeamLights> open() async {
    final lights = SeamLights(
      read: () async => kept,
      write: (value) async {
        kept = value;
        writes++;
      },
    );
    await lights.load();
    return lights;
  }
}

Widget _seam(SeamLights lights, SeamChange? change, {Key? key}) => Padding(
  key: key,
  padding: const .all(20),
  child: LightSeam(
    lights: lights,
    change: change,
    child: const SizedBox(width: 100, height: 40),
  ),
);

Widget _sideways(ScrollController scroll, List<Widget> children) =>
    SingleChildScrollView(
      controller: scroll,
      scrollDirection: .horizontal,
      child: Row(children: children),
    );

Future<void> _show(
  WidgetTester tester,
  List<Widget> seams, {
  bool still = false,
  ScrollController? scroll,
}) => tester.pumpWidget(
  MaterialApp(
    theme: _theme,
    home: MediaQuery(
      data: MediaQueryData(disableAnimations: still),
      child: Align(
        alignment: .topLeft,
        child: SizedBox(
          width: 300,
          height: 200,
          child: ListView(controller: scroll, children: seams),
        ),
      ),
    ),
  ),
);

bool _ticking() => SchedulerBinding.instance.transientCallbackCount > 0;

void main() {
  testWidgets('a change in view is lit once, then only its edge stays', (
    tester,
  ) async {
    final device = _Device();
    final lights = await device.open();
    final seam = _seam(lights, (id: 'a', at: 10));
    await _show(tester, [seam]);
    await tester.pump();
    expect(lit(tester), 1);
    await tester.pump(WsMetrics.motionSeam ~/ 2);
    expect(lit(tester), 1);
    await tester.pump(WsMetrics.motionSeam);
    await tester.pump();
    expect(lit(tester), 0);
    expect(_ticking(), isFalse);
    expect(tester.binding.hasScheduledFrame, isFalse);

    await _show(tester, [const SizedBox()]);
    await _show(tester, [seam]);
    await tester.pump();
    expect(lit(tester), 0);
  });

  testWidgets('a change seen before Liquid was closed is not lit again, a '
      'newer one is', (tester) async {
    final device = _Device();
    await _show(tester, [_seam(await device.open(), (id: 'a', at: 10))]);
    await tester.pumpAndSettle();

    final reopened = await device.open();
    await _show(tester, [
      _seam(reopened, (id: 'a', at: 10), key: const Key('old')),
      _seam(reopened, (id: 'b', at: 20), key: const Key('new')),
    ]);
    await tester.pump();
    expect(lit(tester), 1);
    expect(
      find.descendant(
        of: find.byKey(const Key('new')),
        matching: find.byType(RepaintBoundary),
      ),
      findsOneWidget,
    );
    await tester.pumpAndSettle();
  });

  testWidgets('a change out of view waits without a timer and is lit when it '
      'comes into view', (tester) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final lights = await _Device().open();
    await _show(tester, scroll: scroll, [
      const SizedBox(height: 210),
      _seam(lights, (id: 'a', at: 10)),
      const SizedBox(height: 400),
    ]);
    await tester.pump();
    expect(find.byType(LightSeam, skipOffstage: false), findsOneWidget);
    expect(lit(tester), 0);
    expect(tester.binding.hasScheduledFrame, isFalse);
    scroll.jumpTo(150);
    await tester.pump();
    await tester.pump();
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a place scrolled into view in a sideways scroller is lit', (
    tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final lights = await _Device().open();
    await _show(tester, [
      _sideways(scroll, [
        const SizedBox(width: 310),
        _seam(lights, (id: 'a', at: 10)),
        const SizedBox(width: 400),
      ]),
    ]);
    await tester.pump();
    expect(lit(tester), 0);
    scroll.jumpTo(150);
    await tester.pump();
    await tester.pump();
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a place scrolled out to the left is not lit until it is back', (
    tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final lights = await _Device().open();
    Future<void> show(SeamChange? change) => tester.pumpWidget(
      MaterialApp(
        theme: _theme,
        home: Padding(
          padding: const .only(left: 200),
          child: _sideways(scroll, [
            _seam(lights, change),
            const SizedBox(width: 1200),
          ]),
        ),
      ),
    );
    await show(null);
    scroll.jumpTo(180);
    await tester.pump();
    await show((id: 'a', at: 10));
    await tester.pump();
    expect(lit(tester), 0);
    scroll.jumpTo(0);
    await tester.pump();
    await tester.pump();
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a place below the view in a sliver further down is not lit', (
    tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    final lights = await _Device().open();
    await tester.pumpWidget(
      MaterialApp(
        theme: _theme,
        home: Align(
          alignment: .topLeft,
          child: SizedBox(
            width: 300,
            height: 200,
            child: CustomScrollView(
              controller: scroll,
              slivers: [
                const SliverToBoxAdapter(child: SizedBox(height: 150)),
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const .only(top: 80, bottom: 400),
                    child: _seam(lights, (id: 'a', at: 10)),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(lit(tester), 0);
    scroll.jumpTo(120);
    await tester.pump();
    await tester.pump();
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('all new changes in view run together', (tester) async {
    final lights = await _Device().open();
    await _show(tester, [
      _seam(lights, (id: 'a', at: 10)),
      _seam(lights, (id: 'b', at: 20)),
    ]);
    await tester.pump();
    expect(lit(tester), 2);
    await tester.pump(WsMetrics.motionSeam ~/ 2);
    expect(SchedulerBinding.instance.transientCallbackCount, 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a newer change of the same place is lit, another place is not', (
    tester,
  ) async {
    final lights = await _Device().open();
    await _show(tester, [
      _seam(lights, (id: 'a', at: 10)),
      _seam(lights, (id: 'b', at: 20)),
    ]);
    await tester.pumpAndSettle();
    await _show(tester, [
      _seam(lights, (id: 'c', at: 30)),
      _seam(lights, (id: 'b', at: 20)),
    ]);
    await tester.pump();
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('with reduced motion nothing runs, and the change counts as '
      'seen', (tester) async {
    final device = _Device();
    final lights = await device.open();
    final seam = _seam(lights, (id: 'a', at: 10));
    await _show(tester, still: true, [seam]);
    await tester.pump();
    expect(lit(tester), 0);
    expect(_ticking(), isFalse);
    await _show(tester, [const SizedBox()]);
    await _show(tester, [seam]);
    await tester.pump();
    expect(lit(tester), 0);
  });

  testWidgets('a light stops when its place goes', (tester) async {
    final lights = await _Device().open();
    await _show(tester, [_seam(lights, (id: 'a', at: 10))]);
    await tester.pump();
    expect(_ticking(), isTrue);
    await _show(tester, [const SizedBox()]);
    expect(_ticking(), isFalse);
  });

  testWidgets('what was seen stays small on the device and old changes stay '
      'seen', (tester) async {
    final device = _Device();
    final lights = await device.open();
    final many = [
      for (var at = 1; at <= 400; at++)
        (id: '$at'.padLeft(64, '0').split('').reversed.join(), at: at),
    ];
    for (var from = 0; from < many.length; from += 40) {
      await tester.pumpWidget(
        MaterialApp(
          theme: _theme,
          home: Stack(
            children: [
              for (final change in many.skip(from).take(40))
                _seam(lights, change),
            ],
          ),
        ),
      );
      await tester.pumpAndSettle();
    }
    expect(device.kept!.length, lessThan(4096));
    await _show(tester, [
      _seam(await device.open(), many.first),
      _seam(await device.open(), many.last),
    ]);
    await tester.pump();
    expect(lit(tester), 0);
  });
}
