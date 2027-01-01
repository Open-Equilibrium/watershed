import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/trash_dialog.dart';
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspaces.dart';

class _Workspace() extends Fake implements LiquidWorkspace {
  BridgeTrashItem page(String name) => BridgeTrashItem(
    unreadable: name.startsWith('Lost'),
    kind: .page,
    id: name,
    name: name,
    icon: '',
  );

  @override
  Future<List<BridgeTrashed>> trash() async => [
    for (final name in ['Trip', 'Lost plans', 'Packing'])
      BridgeTrashed(
        action: name,
        original: name,
        actor: const BridgeActor(kind: .person, id: 'me'),
        at: 1,
        review: false,
        area: 'area',
        areaName: 'Private',
        path: const [],
        fallback: false,
        item: page(name),
        below: [
          if (name == 'Trip') ...[page('Lost map'), page('Lost route')],
        ],
      ),
  ];
}

class _Spaces() extends Fake implements Workspaces {
  @override
  final trashed = [(dir: 'Trash-123-Workspace', name: 'Trips', icon: '')];

  @override
  Future<bool> keyUnavailable(WorkspaceEntry entry) async => true;

  WorkspaceEntry? shown;

  @override
  Future<void> showFolder(WorkspaceEntry entry) async => shown = entry;
}

void main() {
  testWidgets(
    'Trash offers the folder and Restore when the key is unreadable',
    (tester) async {
      final spaces = _Spaces();
      await tester.binding.setSurfaceSize(const Size(1200, 800));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: TrashDialog(state: null, spaces: spaces, agents: const []),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Delete for good…'), findsNothing);
      expect(find.text('Restore'), findsOneWidget);
      await tester.tap(find.text('Show folder'));
      await tester.pumpAndSettle();
      expect(spaces.shown, spaces.trashed.single);
    },
  );

  testWidgets('Empty counts unreadable deletions including subpages once', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(600, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: TrashDialog(
          state: WorkspaceState(_Workspace()),
          spaces: null,
          agents: const [],
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Empty…'));
    await tester.pumpAndSettle();
    expect(find.textContaining('3 items with 2 subpages'), findsOneWidget);
    expect(find.textContaining('2 unreadable items'), findsOneWidget);
    expect(find.textContaining('row pages, apps and files'), findsOneWidget);
    expect(find.textContaining('Files can no longer be opened'), findsNothing);
  });
}
