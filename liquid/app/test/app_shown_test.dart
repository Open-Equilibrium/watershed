import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/workspace/app_page.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  testWidgets('a crash after a tree replaces the App in place', (tester) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [const AppPart('Fitness overview')]);
    final view = kit.fake.appViews.keys.single;
    kit.fake.appViews[view]!.add(appShown());
    await tester.pumpAndSettle();
    expect(find.byType(CssView), findsOneWidget);

    kit.fake.appViews[view]!.add(appCrashed('the render broke'));
    await tester.pumpAndSettle();

    expect(find.text('This App could not run.'), findsOneWidget);
    expect(find.text('“the render broke”'), findsOneWidget);
    expect(find.byType(CssView), findsNothing);
  });

  testWidgets(
    'Open as page shows the App and its Code, which lists the files',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, [const AppPart('Fitness overview')]);
      final view = kit.fake.appViews.keys.single;
      kit.fake.appViews[view]!.add(appShown());
      final block = kit.fake.views[kit.page]!.last;
      kit.fake.appSources[block.block] = (
        'app.ts',
        {
          'app.ts': 'export default 1;',
          'ui.tsx': 'export default function Fitness() {}',
        },
      );
      await tester.pumpAndSettle();

      await tap(tester, find.byKey(Key('app more ${block.id}')));
      await tap(
        tester,
        find.descendant(
          of: find.byType(Menu),
          matching: find.text('Open as page'),
        ),
      );
      final open = kit.workspace.open.value;
      expect(open?.app, block.block);
      expect(open?.title, 'Fitness overview');
      kit.fake.appViews[kit.fake.appViews.keys.last]!.add(appShown());
      await tester.pumpAndSettle();

      final header = find.byKey(const Key('app-header'));
      expect(
        find.descendant(of: header, matching: find.text('Fitness overview')),
        findsOneWidget,
      );
      expect(find.byType(CssView), findsWidgets);

      await tap(tester, find.text('Code'));
      expect(find.text('ui.tsx'), findsOneWidget);
      expect(find.text('Tide edits Apps in drafts'), findsOneWidget);
      await tap(tester, find.text('ui.tsx'));
      final code = find.descendant(
        of: find.byType(AppPage),
        matching: find.byType(SelectableText),
      );
      expect(
        tester.widget<SelectableText>(code).data,
        'export default function Fitness() {}',
      );
    },
  );
}
