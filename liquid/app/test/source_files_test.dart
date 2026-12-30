import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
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
    final amount = kit.core
        .now((bridge) => bridge.sourceFile(sourceId: source, inside: ''))
        .columns
        .last
        .id;
    final folder = File(path).parent;
    final above = folder.parent.path;
    final away = folder.renameSync('$above/away');
    value('SUM({$source.$amount})');
    await tester.pumpAndSettle();
    Finder shown(String text) =>
        inside(find.byType(SectionBlock), find.text(text));
    expectOne(shown('–'));
    expect(folders.keys, [above]);

    Future<void> happensAbove(String path) async {
      folders[above]!.add(path);
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await happensAbove('$above/other');
    expect(folders.keys, [above]);
    away.renameSync(folder.path);
    await happensAbove(folder.path);
    expect(folders.keys, [folder.path]);
    expectOne(shown('900'));

    folder.renameSync(away.path);
    unawaited(folders[folder.path]!.close());
    await tester.pumpAndSettle();
    expect(folders.keys, [above]);
    kit.core.file('bank.csv', utf8.encode('${spent}950\n'));
    await happensAbove(folder.path);
    expect(folders.keys, [folder.path]);
    expectOne(shown('950'));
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
    kit.core.file('bank.csv', utf8.encode('${spent}970\n'));
    await happens(tester, path);
    expectOne(shown('970'));

    await watchEnds();
    expect(folders.keys, [folder.path]);
    await watchEnds();
    expect(folders, isEmpty, reason: 'a folder nobody can watch is left alone');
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
