import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/chart_block.dart';
import 'package:liquid/src/workspace/section_block.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  String amountOf(String source) => kit.core
      .now((bridge) => bridge.sourceFile(sourceId: source, inside: ''))
      .columns
      .last
      .id;

  late Map<String, StreamController<String>> folders;
  late List<String> ended;
  final watch = SourcePlatform.watchFolder;

  setUp(() {
    folders = {};
    ended = [];
    SourcePlatform.watchFolder = (folder) {
      expect(folders, isNot(contains(folder)));
      final events = StreamController<String>();
      events.onCancel = () {
        folders.remove(folder);
        ended.add(folder);
      };
      return (folders[folder] = events).stream;
    };
  });

  tearDown(() => SourcePlatform.watchFolder = watch);

  Future<void> happens(WidgetTester tester, String path) async {
    folders[File(path).parent.path]!.add(path);
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }

  const spent = 'Day,Amount\n2026-11-01,';

  String value(String formula) {
    final block = kit
        .change(mutation(.addSection, page: kit.page, text: ''))
        .block!;
    kit.change(
      mutation(
        .editSection,
        page: kit.page,
        block: block,
        edits: [
          BridgeSectionEdit(
            kind: .value,
            at: 1,
            end: 1,
            text: formula,
            style: .paragraph,
            marks: const [],
            level: 0,
          ),
        ],
      ),
    );
    return block;
  }

  testWidgets('what a Page shows over a file computes again when the file is '
      'back', (tester) async {
    final semantics = tester.ensureSemantics();
    await kit.show(tester, [
      TablePart([namedRow(1)]),
      const ChartPart(BridgeChartSetup(kind: .bar, value: .count)),
    ]);
    final [table, chart] = kit.views;
    final path = kit.core.path('bank.csv');
    final source = kit.core.addSource('bank.csv', utf8.encode('${spent}900\n'));
    final amount = kit.core
        .now((bridge) => bridge.sourceFile(sourceId: source, inside: ''))
        .columns
        .last
        .id;
    final sum = 'SUM({$source.$amount})';
    kit.change(
      mutation(
        .setChart,
        page: kit.page,
        block: chart.block,
        chart: BridgeChartSetup(
          kind: .bar,
          source: source,
          value: .sum,
          field: amount,
        ),
      ),
    );
    final share = kit
        .change(
          mutation(
            .addField,
            block: table.block,
            last: true,
            text: 'Share',
            fieldKind: .formula,
          ),
        )
        .field;
    kit.change(
      mutation(.setFieldFormula, block: table.block, field: share, text: sum),
    );
    value(sum);
    await tester.pumpAndSettle();
    Finder inChart(String text) =>
        inside(find.byType(ChartBlock), find.text(text));
    Finder inTable(String text) =>
        inside(find.byType(TableBlock), find.text(text));
    Finder inText(String text) =>
        inside(find.byType(SectionBlock), find.text(text));
    const missing = 'Liquid cannot read the file of this Source.';
    expectOne(inText('900'));
    await kit.showLastColumn(tester);
    expectOne(inTable('900'));
    expectNone(inChart(missing));
    expect(folders.keys, [File(path).parent.path]);

    File(path).deleteSync();
    await happens(tester, path);
    expectOne(inChart(missing));
    expectOne(inChart('Choose data'));
    expectOne(inChart('from bank.csv'));
    expectNone(inChart('No data yet'));
    expectOne(inTable('#REF!'));
    expectOne(inText('900'));
    value(sum);
    await tester.pumpAndSettle();
    expectOne(inText('–'));
    const why = 'Not computed yet: Liquid cannot read a Source it uses.';
    expectOne(find.byTooltip(why));
    expect(find.bySemanticsLabel(RegExp(why)), findsWidgets);

    kit.core.file('bank.csv', utf8.encode('${spent}950\n'));
    await happens(tester, path);
    expectNone(inChart(missing));
    expectOne(inTable('950'));
    expect(inText('950'), findsNWidgets(2));
    expectNone(inText('–'));

    final other = kit.change(
      mutation(.createPage, area: kit.core.areas.single.id, text: 'Other'),
    );
    kit.workspace.open.value = OpenPage(kit.core.areas.single.id, other.page!);
    await tester.pumpAndSettle();
    expect(folders, isEmpty);
    expect(ended, [File(path).parent.path]);

    kit.core.file('bank.csv', utf8.encode('${spent}970\n'));
    kit.workspace.open.value = OpenPage(kit.core.areas.single.id, kit.page);
    await tester.pumpAndSettle();
    expect(inText('970'), findsNWidgets(2));
    semantics.dispose();
  });

  testWidgets('a file is found again when its folder comes back', (
    tester,
  ) async {
    await kit.show(tester, []);
    final path = kit.core.path('bank.csv');
    final source = kit.core.addSource('bank.csv', utf8.encode('${spent}900\n'));
    final amount = amountOf(source);
    final folder = File(path).parent;
    final away = folder.renameSync('${folder.path}-away');
    value('SUM({$source.$amount})');
    await tester.pumpAndSettle();
    away.renameSync(folder.path);
    await happens(tester, folder.path);
    expectOne(inside(find.byType(SectionBlock), find.text('900')));
  });

  testWidgets('a folder is watched on when it was made anew', (tester) async {
    await kit.show(tester, []);
    final path = kit.core.path('bank.csv');
    final source = kit.core.addSource('bank.csv', utf8.encode('${spent}900\n'));
    final amount = kit.core
        .now((bridge) => bridge.sourceFile(sourceId: source, inside: ''))
        .columns
        .last
        .id;
    final folder = File(path).parent;
    value('SUM({$source.$amount})');
    await tester.pumpAndSettle();
    Finder shown(String text) =>
        inside(find.byType(SectionBlock), find.text(text));
    expectOne(shown('900'));

    Future<void> silentEdit(String amount) async {
      kit.core.file('bank.csv', utf8.encode('$spent$amount\n'));
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      expectOne(shown(amount));
    }

    await silentEdit('910');

    Future<void> watchEnds() async {
      unawaited(folders[folder.path]!.close());
      await tester.pump();
      expect(folders, isEmpty);
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    folder.deleteSync(recursive: true);
    folder.createSync();
    kit.core.file('bank.csv', utf8.encode('${spent}950\n'));
    folders[folder.path]!.add(folder.path);
    await watchEnds();
    expect(folders.keys, [folder.path]);
    expectOne(shown('950'));
    await silentEdit('960');
    kit.core.file('bank.csv', utf8.encode('${spent}970\n'));
    await happens(tester, path);
    expectOne(shown('970'));

    await watchEnds();
    expect(folders.keys, [folder.path]);
    await watchEnds();
    expect(folders, isEmpty, reason: 'a folder nobody can watch is left alone');
  });

  Future<String> addFolder(WidgetTester tester) async {
    await kit.show(tester, const [TextPart('October')]);
    kit.core.file('docs/drafts/idea.md');
    await kit.workspace.addSource(
      kit.core.areas.single.id,
      path: kit.core.path('docs'),
    );
    await tester.pumpAndSettle();
    return kit.core.sourcesOf(kit.core.areas.single.id).single.id;
  }

  Future<void> disclose(WidgetTester tester, int row) =>
      tap(tester, find.byKey(const Key('source disclosure')).at(row));

  testWidgets('an open subfolder follows its files and is found again when it '
      'was made anew', (tester) async {
    SourcePlatform.watchFolder = watch;
    final source = await addFolder(tester);
    kit.workspace.open.value = .source(
      kit.core.areas.single.id,
      source,
      inside: 'drafts',
    );
    await tester.pumpAndSettle();
    await disclose(tester, 0);
    await disclose(tester, 1);

    Future<void> lists(String name) async {
      final shown = [
        find.byKey(ValueKey('source entry $name')),
        inside(find.byType(Sidebar), find.text(name)),
      ];
      final waited = Stopwatch()..start();
      while (shown.any((finder) => finder.evaluate().isEmpty) &&
          waited.elapsed < const Duration(seconds: 20)) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
        await tester.pump(const Duration(milliseconds: 300));
      }
      shown.forEach(expectOne);
    }

    await lists('idea.md');
    final reads = kit.core.called('source_folder').length;
    for (var at = 0; at < 50; at++) {
      kit.core.file('docs/drafts/$at.md');
    }
    await lists('0.md');
    expect(
      kit.core.called('source_folder'),
      hasLength(lessThan(reads + 50)),
      reason: 'many changes at once are read together',
    );

    Directory(kit.core.path('docs/drafts')).deleteSync(recursive: true);
    kit.core.file('docs/drafts/anew.md');
    await lists('anew.md');
    kit.core.file('docs/drafts/later.md');
    await lists('later.md');
  });

  testWidgets('parent ignore rules reach an open subfolder', (tester) async {
    final source = await addFolder(tester);
    kit.workspace.open.value = .source(
      kit.core.areas.single.id,
      source,
      inside: 'drafts',
    );
    await tester.pumpAndSettle();
    await disclose(tester, 0);
    await disclose(tester, 1);
    final idea = find.byKey(const ValueKey('source entry idea.md'));
    expectOne(idea);
    final docs = kit.core.now((bridge) => bridge.sourcePath(sourceId: source))!;
    kit.core.file('docs/.gitignore', utf8.encode('*.md'));
    await happens(tester, '$docs/.gitignore');
    expectNone(idea);
    expectNone(inside(find.byType(Sidebar), find.text('idea.md')));
  });

  testWidgets('only the folders that are shown are watched', (tester) async {
    final source = await addFolder(tester);
    final docs = kit.core.now((bridge) => bridge.sourcePath(sourceId: source))!;
    final drafts = '$docs${Platform.pathSeparator}drafts';
    kit.workspace.open.value = .source(kit.core.areas.single.id, source);
    await tester.pumpAndSettle();
    expect(folders.keys, [docs]);
    kit.workspace.open.value = OpenPage(kit.core.areas.single.id, kit.page);
    await tester.pumpAndSettle();
    expect(folders, isEmpty);

    await disclose(tester, 0);
    expect(folders.keys, [docs]);
    await disclose(tester, 1);
    expect(folders.keys, unorderedEquals([docs, drafts]));
    final before = '$drafts${Platform.pathSeparator}idea.md';
    final after = '$docs${Platform.pathSeparator}note.md';
    File(before).renameSync(after);
    folders[drafts]!.add(after);
    await happens(tester, before);
    expectNone(inside(find.byType(Sidebar), find.text('idea.md')));
    expectOne(inside(find.byType(Sidebar), find.text('note.md')));
    await disclose(tester, 0);
    expect(folders, isEmpty);
    await disclose(tester, 0);
    expect(folders.keys, unorderedEquals([docs, drafts]));
    await kit.workspace.removeSource(source);
    await tester.pumpAndSettle();
    expect(folders, isEmpty);
  });

  testWidgets('a Source stays found when what reads it fails', (tester) async {
    await kit.show(tester, []);
    final source = kit.core.addSource('bank.csv', utf8.encode('${spent}900\n'));
    final other = kit.core.file('other.csv', utf8.encode('${spent}50\n'));
    final pick = SourcePlatform.pick;
    addTearDown(() => SourcePlatform.pick = pick);
    SourcePlatform.pick = ({multiple = false}) async => [other];
    final located = <String>[];
    final heard = kit.workspace.located.listen(located.add);
    addTearDown(heard.cancel);
    final told = <String>[];
    kit.workspace.notify = (_, text, {undo, open, openLabel, until}) =>
        told.add(text);
    kit.core.failures['source_changed'] = 'disk full';
    await kit.workspace.locateSource(source, folder: false);
    await tester.pumpAndSettle();
    expect(told, [
      'Liquid uses this file now, but did not compute again what reads it: '
          'disk full',
    ]);
    expect(located, [source]);
    expect(
      kit.core.now((bridge) => bridge.sourcePath(sourceId: source)),
      other,
    );
  });
}
