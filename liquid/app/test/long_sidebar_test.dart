import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'builds.dart';
import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Finder _side(String text) => inside(find.byType(Sidebar), find.text(text));

void main() {
  for (final count in [30, 500]) {
    testWidgets('a sidebar of $count Pages builds only the row that changed, '
        'and none while it is hidden', (tester) async {
      final session = SessionState(FakeAgentHost());
      await session.loadStart();
      final kit = CoreKit();
      await kit.show(tester, [const TextPart('Hello')], session: session);
      final area = kit.core.areas.first.id;
      final pages = [
        for (var index = 0; index < count; index++)
          kit
              .change(mutation(.createPage, area: area, text: 'Page $index'))
              .page!,
      ];
      await tester.pumpAndSettle();
      final shown = [
        for (var index = 0; index < count; index++)
          if (_side('Page $index').evaluate().isNotEmpty) index,
      ];
      final page = shown[4];

      Future<int> renamed(int index, String title) => buildsOf(() async {
        kit.change(mutation(.renamePage, page: pages[index], text: title));
        await tester.pumpAndSettle();
      });

      await renamed(page, 'Once');
      final one = await renamed(page, 'Renamed');
      expectOne(_side('Renamed'));
      expect(one, lessThan(600));

      await tester.tap(_side('Page ${shown[6]}'));
      await tester.pumpAndSettle();
      expect(kit.workspace.open.value!.page, pages[shown[6]]);

      kit.workspace.open.value = null;
      await tester.pumpAndSettle();
      expect(_side('Renamed').hitTestable(), findsNothing);
      await renamed(page, 'Unseen');
      final hidden = await renamed(page, 'Unseen again');
      expect(hidden, lessThan(10));

      kit.workspace.open.value = OpenPage(area, pages[shown[6]]);
      await tester.pumpAndSettle();
      expectOne(_side('Unseen again').hitTestable());
    });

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
