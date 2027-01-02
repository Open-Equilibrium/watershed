import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/read_warning.dart';
import 'package:liquid/src/workspace/local_model.dart';
import 'package:liquid/src/workspace/reread.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'automations_test.dart' show openAutomations;
import 'core_kit.dart';
import 'core_workspace.dart';
import 'fill_kit.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('Retry reaches both reads when their errors match', (
    tester,
  ) async {
    final state = WorkspaceState(CoreWorkspace().bridge);
    addTearDown(state.dispose);
    final calls = <int>[];
    for (final id in [1, 2]) {
      state.readFailedFor(
        Reread(() async {
          calls.add(id);
        }),
        'offline',
      );
    }
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(body: readWarning(state)),
      ),
    );
    await tap(tester, find.text('Retry'));
    await tap(tester, find.text('Retry'));
    expect(calls, [2, 1]);
  });

  testWidgets('automatic activation also needs a Role check', (tester) async {
    final kit = CoreKit()..model = modelAt(.ready);
    await kit.connected();
    kit.core.failures['automation_denial'] = 'offline';
    final setup = sorting(kit);
    final id = await kit.workspace.localModel.setUp(
      table: kit.table,
      name: setup.name,
      fill: fillOf(setup)!,
      everyNew: true,
    );
    expect(kit.core.automation(id!).on_, isFalse);
  });

  testWidgets('a failed Role recheck keeps the changed Automation off', (
    tester,
  ) async {
    final kit = CoreKit()..model = modelAt(.ready);
    await kit.show(tester, [TablePart(const [])]);
    final id = kit.automate(sorting(kit), on: false);
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.byKey(Key('automation $id')));
    final toggle = find.byKey(const Key('automation on'));
    await tap(tester, toggle);
    kit.core.failures['automation_denial'] = 'offline';
    kit.change(
      mutation(
        .setAutomation,
        automation: id,
        automationSetup: sorting(
          kit,
          more: const [BridgeStep(kind: .notify, cells: [], message: 'Sorted')],
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(toggle).onChanged, isNull);
    kit.core.refuseNextQuery = .database;
    await tap(tester, find.text('Switch on'));
    expect(kit.core.automation(id).on_, isFalse);
    await tap(tester, find.text('Retry').first);
    if (find.text('Switch on').evaluate().isNotEmpty) {
      await tap(tester, find.text('Switch on'));
    }
    expect(kit.core.automation(id).on_, isFalse);
  }, variant: const TargetPlatformVariant({.macOS}));

  Future<(CoreKit, String, StreamController<String>)> source(
    WidgetTester tester,
  ) async {
    final events = StreamController<String>.broadcast();
    final watch = SourcePlatform.watchFolder;
    SourcePlatform.watchFolder = (_) => events.stream;
    addTearDown(() async {
      SourcePlatform.watchFolder = watch;
      await events.close();
    });
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('Budget')]);
    final id = kit.core.addSource(
      'cost.csv',
      utf8.encode('Day,Cost\nMon,12\n'),
    );
    await tester.pumpAndSettle();
    return (kit, id, events);
  }

  testWidgets('Retry preserves a Chart configured in another window', (
    tester,
  ) async {
    final (kit, id, _) = await source(tester);
    kit.workspace.open.value = OpenPage.source(kit.core.areas.single.id, id);
    await tester.pumpAndSettle();
    kit.core.refuseKinds = {.setChart};
    await tap(tester, find.text('Use in a Block…'));
    await tap(tester, find.byKey(ValueKey('use in ${kit.page}')));
    kit.core.refuseKinds.clear();
    final block = kit.views.singleWhere((view) => view.kind == .chart).block;
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: block,
        chart: BridgeChartSetup(kind: .pie, source: id, value: .count),
      ),
    );
    await tester.pumpAndSettle();
    BridgeChartSetup current() =>
        kit.core.ask(.chart, page: kit.page, block: block).chart!.setup;
    expect(current().kind.name, 'pie');
    await tap(tester, find.text('Retry'));
    expect(current().kind.name, 'pie');
  });

  testWidgets('Reload restores the Source watch after a failed path lookup', (
    tester,
  ) async {
    final (kit, id, events) = await source(tester);
    kit.core.failures['source_path'] = 'offline';
    kit.workspace.open.value = OpenPage.source(kit.core.areas.single.id, id);
    await tester.pumpAndSettle();
    kit.core.failures.clear();
    await tap(tester, find.text('Reload'));
    expect(kit.workspace.problem.value, isNull);
    expect(find.text('12'), findsOneWidget);
    events.add(kit.core.file('cost.csv', utf8.encode('Day,Cost\nTue,27\n')));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(find.text('27'), findsOneWidget);
  });

  testWidgets('a successful row Page refresh retires its failed read', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [
      TablePart([namedRow(1)]),
    ]);
    final row = kit.core.rowsOf(kit.table).single;
    final rows = kit.workspace.rowPages;
    final place = (await rows.read(kit.table, row.id))!;
    rows.show(kit, [place.page]);
    kit.core.refuseNextQuery = .rowPage;
    rows.watch(kit.table);
    await tester.pumpAndSettle();
    expect(kit.workspace.problem.value, isNotNull);
    rows.watch(kit.table);
    await tester.pumpAndSettle();
    expect(kit.workspace.problem.value, isNull);
    kit.core.refuseNextQuery = .rowPage;
    rows.watch(kit.table);
    await tester.pumpAndSettle();
    kit.workspace.retryRead!();
    await tester.pumpAndSettle();
    expect(kit.workspace.problem.value, isNull);
  });

  testWidgets('a failed area refresh remains recoverable on a Source', (
    tester,
  ) async {
    final (kit, id, _) = await source(tester);
    final area = kit.core.areas.single.id;
    kit.workspace.open.value = OpenPage.source(area, id);
    await tester.pumpAndSettle();
    kit.core.failures['sources'] = 'offline';
    kit.core.addSource('next.csv');
    await tester.pumpAndSettle();
    expect(kit.workspace.problem.value, contains('offline'));
    kit.core.failures.clear();
    expect(find.text('Retry'), findsOneWidget);
    await tap(tester, find.text('Retry'));
    expect(kit.workspace.sources(area).value.length, 2);
  });
}
