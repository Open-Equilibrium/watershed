import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/source.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Finder inSidebar(String text) =>
      find.descendant(of: find.byType(Sidebar), matching: find.text(text));

  testWidgets('a repository Source reads as a GitHub repository, folded or '
      'expanded', (tester) async {
    final handle = tester.ensureSemantics();
    await kit.show(tester, const [], fresh: true);
    final area = kit.fake.areas.single.id;
    await kit.fake.addRepositorySource(
      area: area,
      repository: const BridgeSourceRepository(
        owner: 'Open-Equilibrium',
        name: 'watershed',
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.bySemanticsLabel('watershed, GitHub repository, collapsed'),
      findsOneWidget,
    );
    await tester.tap(inSidebar('watershed'));
    await tester.pumpAndSettle();
    expect(
      find.bySemanticsLabel('watershed, GitHub repository, expanded'),
      findsOneWidget,
    );
    handle.dispose();
  });

  testWidgets('a repository Source unfolds into its lists and opens one', (
    tester,
  ) async {
    await kit.show(tester, const [], fresh: true);
    final area = kit.fake.areas.single.id;
    await kit.fake.addRepositorySource(
      area: area,
      repository: const BridgeSourceRepository(
        owner: 'Open-Equilibrium',
        name: 'watershed',
      ),
    );
    await tester.pumpAndSettle();
    expect(inSidebar('Pull requests'), findsNothing);

    await tester.tap(inSidebar('watershed'));
    await tester.pumpAndSettle();
    expect(inSidebar('Pull requests'), findsOneWidget);
    expect(inSidebar('Issues'), findsOneWidget);
    expect(inSidebar('Branches'), findsOneWidget);

    await tester.tap(inSidebar('Issues'));
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.list, BridgeSourceList.issues);
    expect(find.byKey(const Key('refresh')), findsOneWidget);
  });
}
