import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/explorer.dart';

import 'core_kit.dart';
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
    ..write('ApplyAppDraft', {
      'draft': kit.core.draftOf(kit.page, kit.block),
      'number': 2,
      'confirm': false,
    });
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
  for (final (action, confirm) in [
    ('Apply as v3', 'Apply as v3'),
    ('Discard', 'Discard draft'),
  ]) {
    testWidgets('$action settles only the draft it was pressed on', (
      tester,
    ) async {
      final kit = await _openDraft(tester);
      kit
        ..draft('app.ts', _code(''))
        ..check();
      await tester.pumpAndSettle();
      await tap(tester, find.text('Review changes'));
      await tap(tester, find.text(action));
      kit
        ..draft('later.ts', _swims)
        ..check();
      await tester.pumpAndSettle();
      await tap(tester, find.text(confirm).last);
      await tester.pumpAndSettle();
      expect(kit.core.tables.map((table) => table.name), contains('Habits'));
      expectOne(find.byKey(const Key('app draft')));
      expect(find.text('later.ts'), findsWidgets);
      expect(kit.workspace.open.value?.review, isTrue);
    });
  }

  testWidgets('Code follows a newer draft and lists what Apply made live', (
    tester,
  ) async {
    final kit = await _openDraft(tester);
    await tap(tester, find.text('Review changes'));
    expectNone(find.text('later.ts'));
    await tap(tester, find.text('Versions'));
    kit
      ..draft('later.ts', _swims)
      ..check();
    await tester.pumpAndSettle();
    final open = kit.workspace.open.value!;
    kit.workspace.open.value = .app(
      open.page,
      open.app,
      open.title,
      review: true,
    );
    await tester.pumpAndSettle();
    expect(find.text('later.ts'), findsWidgets);
    kit
      ..draft('latest.ts', _swims)
      ..check();
    await tester.pumpAndSettle();
    expect(find.text('latest.ts'), findsWidgets);
    await tap(tester, find.text('Apply as v3'));
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('app draft')));
    await tap(tester, find.text('later.ts').last);
    expectOne(find.text(_swims));
  });

  testWidgets(
    'a Table added to a live App follows its Page and cannot leave alone',
    (tester) async {
      final kit = await _openDraft(tester, dropsHabits: true);
      final tree = find.byType(Explorer);
      await tap(tester, inside(tree, find.byKey(const Key('disclosure'))));
      final habits = inside(tree, find.text('Habits'));
      expectOne(habits);
      await tap(tester, habits, buttons: kSecondaryButton);
      expectOne(find.text('Belongs to the App Fitness overview'));
      expectNone(find.text('Move to…'));
      expectNone(find.text('Move to Trash'));
      expect(kit.workspace.open.value?.page, kit.page);
    },
  );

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

  testWidgets('a draft that drops rows can be cancelled before applying', (
    tester,
  ) async {
    final kit = await _openDraft(tester);
    kit
      ..draft('app.ts', _code(''))
      ..check();
    await tester.pumpAndSettle();
    final apply = find.text('Apply as v3');
    await tap(tester, apply);
    expectOne(mentioning(['drop', 'Habits', 'with its rows']));
    await tap(tester, find.text('Cancel'));
    expect(kit.applied(.applyAppDraft), isEmpty);
    expect(kit.core.tables.map((table) => table.name), contains('Habits'));
    await tap(tester, apply);
    await tap(tester, apply.last);
    expect(kit.applied(.applyAppDraft).single.confirm, isTrue);
  });

  for (final restores in [false, true]) {
    testWidgets('a yes to ${restores ? 'Restore' : 'Apply'} counts only for '
        'the rows lost when it was asked', (tester) async {
      final kit = await _openDraft(tester, dropsHabits: restores);
      if (restores) {
        await _openVersions(tester);
        await _hover(tester, 'First version');
      } else {
        kit
          ..draft('app.ts', _code(''))
          ..check();
        await tester.pumpAndSettle();
      }
      final action = find.text(restores ? 'Restore' : 'Apply as v3');
      await tap(tester, action);
      final tables = kit.core.tables;
      final habits = tables.firstWhere((table) => table.name == 'Habits');
      kit.core.person({
        'AddRow': {'block': habits.id, 'place': 'Last', 'cells': <Object>[]},
      });
      kit.core.failures['app_drops'] = 'locked';
      await tap(tester, action.last);
      expectOne(find.textContaining('locked'));
      kit.core.failures.clear();
      await tap(tester, find.text('Retry'));
      expect(kit.core.rowsOf(habits.id), hasLength(2));
      expectOne(mentioning(['drop', 'Habits', 'with its rows']));
      await tap(tester, action.last);
      expect(
        kit.core.tables.map((table) => table.name),
        isNot(contains('Habits')),
      );
    });
  }

  testWidgets('a restore that would drop data waits for confirmation', (
    tester,
  ) async {
    final kit = await _openDraft(tester, dropsHabits: true);
    await _openVersions(tester);

    await _hover(tester, 'First version');
    await tap(tester, find.text('Restore'));
    await tester.pumpAndSettle();
    expect(find.text('Restore v1?'), findsOneWidget);
    expectOne(mentioning(['drop', 'Habits', 'with its rows']));

    await tap(tester, find.text('Restore').hitTestable());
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

  testWidgets('a covered version preview still offers Restore when uncovered', (
    tester,
  ) async {
    final kit = await _openDraft(tester, connects: true);
    await _openVersions(tester);
    await _hover(tester, 'First version');
    final gate = kit.core.holds['app_drops'] = Completer();
    await tester.tap(find.text('Restore'));
    await tester.pump();
    final context = tester.element(find.text('Restore v1?'));
    unawaited(
      showDialog<void>(
        context: context,
        builder: (_) => const AlertDialog(title: Text('Other')),
      ),
    );
    await tester.pump();
    gate.complete();
    await tester.pump(const Duration(seconds: 1));
    Navigator.of(tester.element(find.text('Other'))).pop();
    await tester.pumpAndSettle();
    expect(kit.applied(.restoreAppVersion), isEmpty);
    final save = kit.core.gate = Completer<void>();
    await tester.tap(find.text('Restore').hitTestable());
    await tester.tap(find.text('Restore').hitTestable());
    unawaited(
      showDialog<void>(
        context: context,
        builder: (_) => const AlertDialog(title: Text('Other')),
      ),
    );
    await tester.pump();
    save.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Other'));
    expect(kit.applied(.restoreAppVersion).single.confirm, isFalse);
  });

  testWidgets('a failed version preview can be cancelled without applying', (
    tester,
  ) async {
    final kit = await _openDraft(tester, connects: true);
    await _openVersions(tester);
    await _hover(tester, 'First version');
    kit.core.failures['app_drops'] = 'read failed';
    await tap(tester, find.text('Restore'));
    expectOne(find.text('Retry'));
    await tap(tester, find.text('Cancel'));
    expectNone(find.text('Restore v1?'));
    expect(kit.applied(.restoreAppVersion), isEmpty);
  });

  testWidgets('review lists a new connection, and a restore that drops nothing '
      'is not sent as confirmed', (tester) async {
    final kit = await _openDraft(tester, connects: true);
    await tap(tester, find.text('Review changes'));
    expectOne(find.byKey(const Key('review connection workouts')));
    expectOne(find.bySemanticsLabel(RegExp('removed: $_swims')));

    await tap(tester, find.text('Versions'));
    await _hover(tester, 'First version');
    await tap(tester, find.text('Restore'));
    final applied = kit.core.applied.last;
    expect(applied.kind, BridgeMutationKind.restoreAppVersion);
    expect(applied.confirm, isFalse);
  });
}
