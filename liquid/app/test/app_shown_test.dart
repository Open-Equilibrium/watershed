import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

const _fitness = '''
import { useState } from "liquid:app";

export default function Fitness() {
  const [broken, setBroken] = useState(false);
  if (broken) throw new Error("the render broke");
  return (
    <main>
      <p>Total {642} min</p>
      <button onClick={() => setBroken(true)}>Break</button>
    </main>
  );
}
''';

final _total = find.bySemanticsLabel('Total 642 min');

Future<CoreKit> _shown(WidgetTester tester) async {
  final kit = CoreKit(statusBar: true);
  await kit.show(tester, [const AppPart('Fitness overview', ui: _fitness)]);
  await kit.appShows(tester, _total);
  return kit;
}

const _journey = AppPart(
  'Journey',
  ui: """
import { useState } from "liquid:app";
export default function Journey() {
  const [changed, change] = useState(false);
  return <main><button onClick={() => change(true)}>{changed ? "Changed" : "Change"}</button>
    <details><summary>More places</summary><input /></details></main>;
}
""",
);

void main() {
  testWidgets('a recent App keeps its edits until the Page needs memory', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [_journey, TextPart('Line\n' * 160)]);
    final change = find.bySemanticsLabel('Change');
    await kit.appShows(tester, change);
    await tester.tapAt(tester.getCenter(change));
    final changed = find.bySemanticsLabel('Changed');
    await kit.appShows(tester, changed);
    await tester.tapAt(tester.getCenter(find.bySemanticsLabel('More places')));
    final field = find.descendant(
      of: find.byType(CssView),
      matching: find.byType(TextField),
    );
    await kit.appShows(tester, field);
    await tester.enterText(field, 'Café');
    primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    final scroll = Scrollable.of(tester.element(find.byType(CssView))).position;
    Future<void> jump(double to) async {
      scroll.jumpTo(to);
      await tester.pumpAndSettle();
    }

    await jump(2000);
    expect(find.byType(CssView), findsNothing);
    await jump(0);
    await kit.appShows(tester, find.byType(CssView));
    expect(changed, findsOneWidget);
    expect(find.text('Café'), findsOneWidget);
    await jump(2000);
    tester.binding.handleMemoryPressure();
    await tester.pumpAndSettle();
    await jump(0);
    await kit.appShows(tester, change);
  });

  testWidgets('returning from Code keeps the App scroll position', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [
      const AppPart(
        'Tall',
        ui: 'export default function Tall() { return <main style={{height:3000}}>Trip</main>; }',
      ),
    ]);
    final view = kit.views.single;
    kit.workspace.open.value = .app(kit.page, view.block, view.title);
    final app = find.byType(CssView);
    await kit.appShows(tester, find.bySemanticsLabel('Trip'));
    ScrollPosition scroll() => Scrollable.of(tester.element(app)).position;
    scroll().jumpTo(800);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Code'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('App'));
    await tester.pumpAndSettle();
    expect(scroll().pixels, 800);
  });

  testWidgets('leaving the App page closes its worker view', (tester) async {
    final kit = await _shown(tester);
    final view = kit.views.single;
    kit.workspace.open.value = .app(kit.page, view.block, view.title);
    await tester.pumpAndSettle();
    await kit.appShows(tester, _total);
    final id = tester.widget<CssView>(find.byType(CssView)).app.view;
    await tester.pumpWidget(const SizedBox());
    expect(
      kit.core.called('close_app_view').map((call) => call['view']),
      contains(id),
    );
  });

  testWidgets('an App that could not run starts again in place', (
    tester,
  ) async {
    final kit = await _shown(tester);
    await tap(tester, find.bySemanticsLabel('Break'));
    await kit.appShows(tester, find.text('Start again'));

    await tap(tester, find.text('Start again'));
    await kit.appShows(tester, _total);

    expect(find.text('This App could not run.'), findsNothing);
  });

  testWidgets('a crash after a tree replaces the App in place', (tester) async {
    final kit = await _shown(tester);

    await tap(tester, find.bySemanticsLabel('Break'));
    await kit.appShows(tester, find.text('This App could not run.'));

    expect(find.textContaining('the render broke'), findsOneWidget);
    expect(find.byType(CssView), findsNothing);
  });
}
