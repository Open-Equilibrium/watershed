import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/diff/file_tile.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'core_kit.dart';
import 'diff_kit.dart';
import 'focus_kit.dart';
import 'seam_kit.dart';

String _code(String tables) =>
    '''
import { app, checkbox, connection, table, text } from "liquid:app";

const habits = table("Habits", { name: text(), done: checkbox() });

export default app({
  tables: { $tables },
  connections: { workouts: connection() },
});
''';

const _swims = 'export const swims = true;';
const _sinks = 'export const swims = false;';

class _DraftKit() extends CoreKit {
  late final String block = views.last.block;

  void write(String mutation, Map<String, Object?> change) => core.person({
    mutation: {'page': page, 'block': block, ...change},
  });

  void draft(String path, String text) =>
      write('SetAppDraftFile', {'path': path, 'text': text});

  void check() => write('SetAppDraftCheck', {
    'summary': 'built, 3 actions and 5 clicks passed on test data',
  });
}

Future<_DraftKit> _openDraft(
  WidgetTester tester, {
  bool connects = false,
  bool dropsHabits = false,
  bool byAgent = false,
}) async {
  final kit = _DraftKit();
  await kit.show(tester, [
    const TablePart(name: 'Workouts', []),
    AppPart('Fitness overview', code: _code(dropsHabits ? '' : 'habits')),
  ]);
  kit
    ..draft('app.ts', _code('habits'))
    ..draft('notes.ts', _swims)
    ..write('SetAppDraftSummary', {'summary': 'Adds a swim filter'})
    ..check()
    ..write('ApplyAppDraft', {'number': 2});
  final habits = kit.core.tables.firstWhere((table) => table.name == 'Habits');
  kit.core.person({
    'AddRow': {'block': habits.id, 'place': 'Last', 'cells': <Object>[]},
  });
  if (byAgent) {
    kit.core.allowAgent();
    kit.core.agent('app draft write', {
      'app': kit.block,
      'path': 'notes.ts',
      'text': _sinks,
    });
  } else {
    kit.draft('notes.ts', _sinks);
  }
  if (connects) {
    final workouts = kit.core.tables.firstWhere(
      (table) => table.name == 'Workouts',
    );
    kit.write('SetAppDraftConnection', {
      'alias': 'workouts',
      'table': workouts.id,
    });
  }
  if (!byAgent) kit.check();
  kit.core.applied.clear();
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
  final mouse = await tester.createGesture(kind: .mouse);
  await mouse.addPointer(location: .zero);
  addTearDown(mouse.removePointer);
  await mouse.moveTo(tester.getCenter(find.text(text)));
  await tester.pumpAndSettle();
}

void main() {
  for (final byAgent in [true, false]) {
    testWidgets('a draft by ${byAgent ? 'an agent' : 'a person'} shows '
        '${byAgent ? 'the' : 'no'} Light seam', (tester) async {
      await _openDraft(tester, byAgent: byAgent);
      expect(
        seamOver(find.byKey(const Key('app draft'))),
        byAgent ? findsOneWidget : findsNothing,
      );
    });
  }

  testWidgets('Review changes lists the connections the draft changes', (
    tester,
  ) async {
    await _openDraft(tester, connects: true);

    await tap(tester, find.text('Review changes'));

    expect(find.byKey(const Key('review connection workouts')), findsOneWidget);
    expect(
      find.descendant(
        of: find.byKey(const Key('review connection workouts')),
        matching: find.text('Connects workouts → Workouts'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('Review changes stacks the changed files beside a tree of all, '
      'and an unchanged file shows its text', (tester) async {
    await _openDraft(tester);
    await tap(tester, find.text('Review changes'));

    for (final change in ['removed: $_swims', 'added: $_sinks']) {
      expect(find.bySemanticsLabel(RegExp(change)), findsOneWidget);
    }
    expect(find.text('M'), findsOneWidget);
    expect(find.text('app.ts'), findsOneWidget);
    expect(find.text('Tide edits Apps in drafts'), findsNothing);

    await tap(tester, find.text('app.ts'));
    expect(find.text('Tide edits Apps in drafts'), findsOneWidget);
    expect(find.text(_code('habits')), findsOneWidget);

    await tap(tester, find.text('notes.ts'));
    expect(find.text('Tide edits Apps in drafts'), findsNothing);
  });

  testWidgets(
    'Tab reaches the files of an App, ↑ and ↓ choose one and a screen '
    'reader hears it',
    (tester) async {
      await _openDraft(tester);
      await tap(tester, find.text('Review changes'));
      await tabToFiles(tester);
      for (final (step, name, source)
          in <(LogicalKeyboardKey, String, Matcher)>[
            (.arrowUp, 'app.ts', findsOneWidget),
            (.arrowDown, 'notes.ts', findsNothing),
          ]) {
        await key(tester, step);
        expect(find.text('Tide edits Apps in drafts'), source);
        expect(
          tester.getSemantics(inside(find.byType(FileTile), find.text(name))),
          isSemantics(isSelected: true, isLiveRegion: true),
        );
        final ring = inside(find.byType(FileTile), find.byType(FocusRing));
        expect(tester.widget<FocusRing>(ring).shown, isTrue);
      }
      expect(ringedHeaders(tester), isEmpty);
    },
  );

  testWidgets('versions are dated as those of a Page', (tester) async {
    await _openDraft(tester);
    await _openVersions(tester);
    expect(find.textContaining('Today '), findsNWidgets(2));
  });

  testWidgets('a restore that would drop data waits for confirmation', (
    tester,
  ) async {
    final kit = await _openDraft(tester, dropsHabits: true);
    await _openVersions(tester);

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

    final applied = kit.core.applied.last;
    expect(applied.kind, BridgeMutationKind.restoreAppVersion);
    expect(applied.version, 1);
    expect(applied.confirm, isTrue);
    expect(
      kit.core.tables.map((table) => table.name),
      isNot(contains('Habits')),
    );
  });

  testWidgets('a restore that drops nothing applies at once, without a '
      'question', (tester) async {
    final kit = await _openDraft(tester);
    await _openVersions(tester);

    await _hover(tester, 'First version');
    await tap(tester, find.text('Restore'));
    expect(find.text('Restore v1?'), findsNothing);

    final applied = kit.core.applied.last;
    expect(applied.kind, BridgeMutationKind.restoreAppVersion);
    expect(applied.version, 1);
    expect(applied.confirm, isFalse);
  });
}
