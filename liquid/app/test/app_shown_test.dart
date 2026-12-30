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

void main() {
  testWidgets('a crash after a tree replaces the App in place', (tester) async {
    final kit = await _shown(tester);

    await tap(tester, find.bySemanticsLabel('Break'));
    await kit.appShows(tester, find.text('This App could not run.'));

    expect(find.textContaining('the render broke'), findsOneWidget);
    expect(find.byType(CssView), findsNothing);
  });
}
