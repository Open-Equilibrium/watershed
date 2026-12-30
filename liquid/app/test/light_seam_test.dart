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

  Future<SeamLights> open() async {
    final lights = SeamLights(
      read: () async => kept,
      write: (value) async {
        kept = value;
      },
    );
    await lights.load();
    return lights;
  }
}

Widget _seam(SeamLights lights, SeamChange? change) => Padding(
  padding: const .all(20),
  child: LightSeam(
    lights: lights,
    change: change,
    child: const SizedBox(width: 100, height: 40),
  ),
);

Future<void> _show(WidgetTester tester, List<Widget> seams) =>
    tester.pumpWidget(
      MaterialApp(
        theme: _theme,
        home: Align(
          alignment: .topLeft,
          child: SizedBox(
            width: 300,
            height: 200,
            child: ListView(children: seams),
          ),
        ),
      ),
    );

bool _ticking() => SchedulerBinding.instance.transientCallbackCount > 0;

void main() {
  testWidgets('all new changes in view run together, a newer one alone', (
    tester,
  ) async {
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

    await _show(tester, [
      _seam(lights, (id: 'c', at: 30)),
      _seam(lights, (id: 'b', at: 20)),
    ]);
    await tester.pump();
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a light stops when its place goes', (tester) async {
    final lights = await _Device().open();
    await _show(tester, [_seam(lights, (id: 'a', at: 10))]);
    await tester.pump();
    expect(_ticking(), isTrue);
    await _show(tester, [const SizedBox()]);
    expect(_ticking(), isFalse);
  });
}
