import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/workspace/app_page.dart';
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

void main() {
  testWidgets('a crash after a tree replaces the App in place', (tester) async {
    final kit = await _shown(tester);

    await tap(tester, find.bySemanticsLabel('Break'));
    await kit.appShows(tester, find.text('This App could not run.'));

    expect(find.textContaining('the render broke'), findsOneWidget);
    expect(find.byType(CssView), findsNothing);
  });

  testWidgets(
    'Open as page shows the App and its Code, which lists the files',
    (tester) async {
      final kit = await _shown(tester);
      final block = kit.views.single;

      await tap(tester, find.byKey(Key('app more ${block.id}')));
      await tap(tester, inside(find.byType(Menu), find.text('Open as page')));
      final open = kit.workspace.open.value;
      expect(open?.app, block.block);
      expect(open?.title, 'Fitness overview');

      final header = find.byKey(const Key('app-header'));
      expectOne(inside(header, find.text('Fitness overview')));
      await kit.appShows(tester, inside(find.byType(AppPage), _total));

      await tap(tester, find.text('Code'));
      expectTexts(['ui.tsx', 'Tide edits Apps in drafts']);
      await tap(tester, find.text('ui.tsx'));
      final code = inside(find.byType(AppPage), find.byType(SelectableText));
      expect(tester.widget<SelectableText>(code).data, _fitness);
    },
  );
}
