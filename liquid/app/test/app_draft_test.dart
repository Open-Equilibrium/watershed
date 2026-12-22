import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';
import 'seam_kit.dart';

const _draft = BridgeAppDraft(
  files: [BridgeAppFile(path: 'ui.tsx', text: 'New line\n')],
  check: 'built, 3 actions and 5 clicks passed on test data',
  author: BridgeActor(kind: BridgeActorKind.person, id: 'benedikt'),
  changes: [
    BridgeAppChange(
      path: 'ui.tsx',
      kind: BridgeAppChangeKind.changed,
      patch: '@@ -1,1 +1,1 @@\n-Old line\n+New line\n',
    ),
  ],
  connections: [],
);

BridgeAppDraft _withConnections(List<BridgeDraftConnection> connections) =>
    BridgeAppDraft(
      files: _draft.files,
      check: _draft.check,
      author: _draft.author,
      changes: _draft.changes,
      connections: connections,
    );

const _versions = [
  BridgeAppVersion(
    number: 1,
    action: 'first',
    at: 0,
    author: BridgeActor(kind: BridgeActorKind.person, id: 'benedikt'),
    summary: 'First version',
    inUse: false,
  ),
  BridgeAppVersion(
    number: 2,
    action: 'second',
    at: 0,
    author: BridgeActor(kind: BridgeActorKind.person, id: 'benedikt'),
    summary: 'Adds a swim filter',
    inUse: true,
  ),
];

Future<PageKit> _openDraft(
  WidgetTester tester, [
  BridgeAppDraft draft = _draft,
]) async {
  final kit = PageKit();
  await kit.show(tester, [
    AppPart('Fitness overview', draft: draft, versions: _versions),
  ]);
  final view = kit.fake.appViews.keys.single;
  kit.fake.appViews[view]!.add(
    appTree({'type': 'Stack', 'props': {}, 'children': []}),
  );
  kit.fake.appSources[kit.fake.views[kit.page]!.last.block] = (
    'app.ts',
    {'app.ts': 'export default 1;', 'ui.tsx': 'Old line\n'},
  );
  await tester.pumpAndSettle();
  return kit;
}

Future<void> _openVersions(WidgetTester tester) async {
  await tap(tester, find.text('Review changes'));
  await tester.pumpAndSettle();
  await tap(tester, find.text('Versions'));
  await tester.pumpAndSettle();
}

Future<void> _hover(WidgetTester tester, String text) async {
  final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
  await mouse.addPointer(location: Offset.zero);
  addTearDown(mouse.removePointer);
  await mouse.moveTo(tester.getCenter(find.text(text)));
  await tester.pumpAndSettle();
}

void main() {
  for (final (writer, kind, id, seamed) in [
    ('an agent', BridgeActorKind.agent, 'liquid-ai', findsOneWidget),
    ('a person', BridgeActorKind.person, 'benedikt', findsNothing),
  ]) {
    testWidgets('a draft by $writer shows '
        '${seamed == findsNothing ? 'no' : 'the'} Light seam', (tester) async {
      await _openDraft(
        tester,
        BridgeAppDraft(
          files: _draft.files,
          check: _draft.check,
          author: BridgeActor(kind: kind, id: id),
          changes: _draft.changes,
          connections: _draft.connections,
        ),
      );
      expect(seamOver(find.byKey(const Key('app draft'))), seamed);
    });
  }

  testWidgets('Review changes lists the connections the draft changes', (
    tester,
  ) async {
    await _openDraft(
      tester,
      _withConnections(const [
        BridgeDraftConnection(alias: 'workouts', table: 'Workouts'),
      ]),
    );

    await tap(tester, find.text('Review changes'));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 200)),
    );
    await tester.pumpAndSettle();

    expect(find.byKey(const Key('review connection workouts')), findsOneWidget);
    expect(
      find.descendant(
        of: find.byKey(const Key('review connection workouts')),
        matching: find.text('Connects workouts → Workouts'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('a restore that would drop data waits for confirmation', (
    tester,
  ) async {
    final kit = await _openDraft(tester);
    await _openVersions(tester);
    kit.fake.drops = const ['the Table Habits with its rows'];

    await _hover(tester, 'First version');
    await tap(tester, find.text('Restore'));
    await tester.pumpAndSettle();
    expect(find.text('Restore v1?'), findsOneWidget);
    expect(
      find.text('This would drop the Table Habits with its rows.'),
      findsOneWidget,
    );

    await tap(tester, find.text('Restore'));
    await tester.pumpAndSettle();

    final applied = kit.fake.applied.last;
    expect(applied.kind, BridgeMutationKind.restoreAppVersion);
    expect(applied.version, 1);
    expect(applied.confirm, isTrue);
  });

  testWidgets('a restore that drops nothing applies at once, without a '
      'question', (tester) async {
    final kit = await _openDraft(tester);
    await _openVersions(tester);

    await _hover(tester, 'First version');
    await tap(tester, find.text('Restore'));
    expect(find.text('Restore v1?'), findsNothing);

    final applied = kit.fake.applied.last;
    expect(applied.kind, BridgeMutationKind.restoreAppVersion);
    expect(applied.version, 1);
    expect(applied.confirm, isFalse);
  });
}
