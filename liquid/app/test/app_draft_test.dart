import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/session/agents_state.dart';
import 'package:liquid/src/workspace/app_draft.dart';

import 'fake_backend.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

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
  testWidgets('a draft by a persistent agent shows the agent name', (
    tester,
  ) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [
      AppPart(
        'Fitness overview',
        draft: BridgeAppDraft(
          files: _draft.files,
          check: _draft.check,
          author: const BridgeActor(
            kind: BridgeActorKind.agent,
            id: 'agent-Scribe',
          ),
          changes: _draft.changes,
          connections: const [],
        ),
        versions: _versions,
      ),
    ]);
    final shell = tester.widget<AgentShell>(find.byType(AgentShell));
    shell.state!.agents.list.value = [
      HostAgent(address: null, agent: agentOf('Scribe')),
    ];
    await tester.pumpAndSettle();
    await tap(tester, find.text('Review changes'));
    await tester.pumpAndSettle();
    expect(find.text('Draft by Scribe for you · checked'), findsOneWidget);
  });

  testWidgets('a draft row shows its writer, check and the apply target', (
    tester,
  ) async {
    await _openDraft(tester);

    expect(find.text('Draft by You · checked'), findsOneWidget);
    expect(
      find.text('built, 3 actions and 5 clicks passed on test data'),
      findsOneWidget,
    );
    expect(find.text('Review changes'), findsOneWidget);
    expect(find.text('Discard'), findsOneWidget);
    expect(find.text('Apply as v3'), findsOneWidget);
    expect(find.text('v2'), findsOneWidget);
  });

  testWidgets(
    'a draft written elsewhere shows on the App Block as it changes',
    (tester) async {
      final kit = PageKit();
      await kit.show(tester, [
        const AppPart('Fitness overview', versions: _versions),
      ]);
      final block = kit.fake.views[kit.page]!.last.block;
      expect(find.text('Apply as v3'), findsNothing);

      kit.fake.appSummaries[block] = BridgeApp(
        actions: const [],
        connections: const [],
        draft: _draft,
        versions: _versions,
      );
      kit.fake.announce(
        BridgeResource(kind: BridgeResourceKind.app, block: block),
      );
      await tester.pumpAndSettle();

      expect(find.text('Apply as v3'), findsOneWidget);
    },
  );

  testWidgets('an unchecked draft cannot be applied and says why on hover', (
    tester,
  ) async {
    final kit = await _openDraft(
      tester,
      const BridgeAppDraft(
        files: [BridgeAppFile(path: 'ui.tsx', text: 'New line\n')],
        check: null,
        author: BridgeActor(kind: BridgeActorKind.person, id: 'benedikt'),
        changes: [],
        connections: [],
      ),
    );

    await tap(tester, find.text('Apply as v3'));
    await tester.pumpAndSettle();
    expect(
      kit.fake.applied.where(
        (mutation) => mutation.kind == BridgeMutationKind.applyAppDraft,
      ),
      isEmpty,
    );

    final tooltip = tester.widget<Tooltip>(
      find
          .ancestor(
            of: find.text('Apply as v3'),
            matching: find.byType(Tooltip),
          )
          .first,
    );
    expect(tooltip.message, 'Check this draft first.');
  });

  testWidgets('Apply as v3 applies the draft as the next version', (
    tester,
  ) async {
    final kit = await _openDraft(tester);

    await tap(tester, find.text('Apply as v3'));
    await tester.pumpAndSettle();

    final applied = kit.fake.applied.last;
    expect(applied.kind, BridgeMutationKind.applyAppDraft);
    expect(applied.version, 3);
    expect(applied.text, isNull, reason: 'the core names the version');
    expect(applied.confirm, isFalse);
  });

  testWidgets('Review changes opens Code with the changed file and its lines', (
    tester,
  ) async {
    await _openDraft(tester);

    await tap(tester, find.text('Review changes'));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 200)),
    );
    await tester.pumpAndSettle();

    expect(find.text('changed'), findsOneWidget);
    expect(find.text('Old line'), findsOneWidget);
    expect(find.text('New line'), findsOneWidget);
  });

  testWidgets(
    'Review changes opens the Full View, where the draft can still be applied or discarded',
    (tester) async {
      final kit = await _openDraft(tester);

      await tap(tester, find.text('Review changes'));
      await tester.pumpAndSettle();

      expect(find.byKey(const Key('app-header')), findsOneWidget);
      expect(find.text('Discard'), findsOneWidget);
      await tester.tap(find.text('Apply as v3'));
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 200)),
      );
      await tester.pump();
      expect(kit.fake.applied.last.kind, BridgeMutationKind.applyAppDraft);
    },
  );

  testWidgets('a draft row names the Table each connection binds or drops', (
    tester,
  ) async {
    await _openDraft(
      tester,
      _withConnections(const [
        BridgeDraftConnection(alias: 'workouts', table: 'Workouts'),
        BridgeDraftConnection(alias: 'habits', table: null),
      ]),
    );

    expect(find.text('Connects workouts → Workouts'), findsOneWidget);
    expect(find.text('Disconnects habits'), findsOneWidget);
  });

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

  testWidgets('Discard asks first and then discards the draft', (tester) async {
    final kit = await _openDraft(tester);

    await tap(tester, find.text('Discard'));
    await tester.pumpAndSettle();
    expect(find.text('Discard the draft?'), findsOneWidget);
    expect(
      kit.fake.applied.where(
        (change) => change.kind == BridgeMutationKind.discardAppDraft,
      ),
      isEmpty,
    );

    await tap(tester, find.text('Discard draft'));
    await tester.pumpAndSettle();
    expect(kit.fake.applied.last.kind, BridgeMutationKind.discardAppDraft);
  });

  testWidgets('Versions marks the version in use and restores on hover', (
    tester,
  ) async {
    final kit = await _openDraft(tester);
    await _openVersions(tester);

    expect(find.text('In use'), findsOneWidget);
    expect(find.text('Adds a swim filter'), findsOneWidget);
    expect(find.text('Restore'), findsNothing);
    expect(
      find.text(
        'Restoring keeps the data. Liquid asks first if a version would drop any.',
      ),
      findsOneWidget,
    );

    await _hover(tester, 'First version');
    await tap(tester, find.text('Restore'));
    await tester.pumpAndSettle();

    final applied = kit.fake.applied.last;
    expect(applied.kind, BridgeMutationKind.restoreAppVersion);
    expect(applied.version, 1);
    expect(applied.confirm, isFalse);
  });

  testWidgets('a draft that would drop data asks in its dialog first', (
    tester,
  ) async {
    final kit = PageKit(statusBar: true);
    await kit.show(tester, [
      const AppPart('Fitness overview', draft: _draft, versions: _versions),
    ]);
    kit.fake.drops = const ['the Table Habits with its rows'];

    await tap(tester, find.text('Apply as v3'));
    await tester.pumpAndSettle();

    expect(find.text('Apply as v3?'), findsOneWidget);
    expect(
      find.text('This would drop the Table Habits with its rows.'),
      findsOneWidget,
    );
    expect(
      find.textContaining('Liquid did not save this change'),
      findsNothing,
    );
  });

  testWidgets('Restore shows when a version row has keyboard focus', (
    tester,
  ) async {
    await _openDraft(tester);
    await _openVersions(tester);
    expect(find.text('Restore'), findsNothing);

    await tabTo(tester, find.byType(AppVersionsView));

    expect(find.text('Restore'), findsOneWidget);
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
}
