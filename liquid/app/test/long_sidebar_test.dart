import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'builds.dart';
import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Finder _side(String text) => inside(find.byType(Sidebar), find.text(text));

void main() {
  for (final count in [30, 500]) {
    testWidgets('a sidebar of $count threads builds none while it is hidden', (
      tester,
    ) async {
      List<BridgeThreadSummary> threads(String first) => [
        for (var index = 0; index < count; index++)
          threadOf(
            'thread-$index',
            title: index == 0 ? first : 'Thread $index',
            updatedMs: 1000000 - index,
          ),
      ];
      final host = FakeAgentHost()..threadList = threads('Before');
      final session = SessionState(host);
      await session.loadStart();
      final kit = CoreKit();
      await kit.show(tester, [const TextPart('Hello')], session: session);
      final page = kit.workspace.open.value!;
      expect(_side('Before').hitTestable(), findsNothing);

      final hidden = await buildsOf(() async {
        host.announceThreads(threads('After'));
        await tester.pumpAndSettle();
        await tester.pump(const Duration(minutes: 1));
      }, within: Sidebar);
      expect(hidden, 0);

      kit.workspace.open.value = null;
      await tester.pumpAndSettle();
      expectOne(_side('After').hitTestable());
      kit.workspace.open.value = page;
      await tester.pumpAndSettle();
    });
  }
}
