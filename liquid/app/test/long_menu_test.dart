import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/lookup.dart' show titled;
import 'package:liquid/src/workspace/table_pickers.dart';

import 'builds.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

Widget _own(List<MenuEntry> entries) => Scaffold(
  body: Align(
    alignment: .topLeft,
    child: Menu(width: 240, entries: entries),
  ),
);

List<MenuEntry> _rows(int count, [ValueChanged<int>? onTap]) => [
  for (var index = 0; index < count; index++)
    MenuRow(label: 'Entry $index', onTap: () => onTap?.call(index)),
];

bool _lit(WidgetTester tester, String label) => find
    .ancestor(of: find.text(label), matching: find.byType(Container))
    .evaluate()
    .map((element) => (element.widget as Container).decoration)
    .whereType<BoxDecoration>()
    .any((look) => look.color == WsPalette.light.glassHighlight);

bool _inView(WidgetTester tester, String label) {
  final menu = tester.getRect(find.byType(Menu));
  final row = tester.getRect(find.text(label));
  return row.top >= menu.top && row.bottom <= menu.bottom;
}

Future<TestGesture> _mouseAt(WidgetTester tester, Offset at) async {
  final mouse = await tester.createGesture(kind: .mouse);
  await mouse.addPointer(location: .zero);
  addTearDown(mouse.removePointer);
  await mouse.moveTo(at);
  await tester.pumpAndSettle();
  return mouse;
}

void _window(WidgetTester tester, double height) {
  tester.view
    ..physicalSize = Size(800, height)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

class const _Typed({required final int count, final ValueChanged<int>? onTake})
    extends StatefulWidget {
  @override
  State<_Typed> createState() => _TypedState();
}

class _TypedState() extends State<_Typed> {
  var _query = '';

  @override
  Widget build(BuildContext context) {
    final found = [
      for (var index = 0; index < widget.count; index++)
        if ('Entry $index'.contains(_query)) index,
    ];
    return Scaffold(
      body: SizedBox(
        width: 300,
        height: 400,
        child: Column(
          children: [
            Flexible(
              child: ChoiceList(
                count: found.length,
                resetOn: _query,
                headings: const {0: 'Entries'},
                header: TextField(
                  autofocus: true,
                  onChanged: (text) => setState(() => _query = text),
                ),
                onChoose: (index) => widget.onTake?.call(found[index]),
                itemBuilder: (context, index) => Text('Entry ${found[index]}'),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

void main() {
  for (final count in [30, 500]) {
    group('a menu of $count entries', () {
      testWidgets('lights a hovered row without building the others', (
        tester,
      ) async {
        await pumpApp(tester, _own(_rows(count)));
        final mouse = await _mouseAt(
          tester,
          tester.getCenter(find.text('Entry 3')),
        );
        expect(_lit(tester, 'Entry 3'), isTrue);
        final builds = await buildsOf(() async {
          await mouse.moveTo(tester.getCenter(find.text('Entry 5')));
          await tester.pump();
        });
        expect(_lit(tester, 'Entry 3'), isFalse);
        expect(_lit(tester, 'Entry 5'), isTrue);
        expect(builds, lessThan(200));
      });

      testWidgets('builds only what fits in the window', (tester) async {
        _window(tester, 1200);
        final builds = await buildsOf(
          () => pumpApp(tester, _own(_rows(count))),
        );
        expect(builds, lessThan(1500));
        expect(
          tester.getSize(find.byType(Menu)).height,
          count == 30 ? 30 * WsMetrics.rowMenu + 2 * WsMetrics.space2 : 1200,
        );
      });

      testWidgets('takes ↑, ↓, Home, End and Enter and keeps the marked entry '
          'in view', (tester) async {
        _window(tester, 500);
        final taken = <int>[];
        await pumpApp(tester, _own(_rows(count, taken.add)));
        final last = 'Entry ${count - 1}';
        await tester.sendKeyEvent(.arrowUp);
        await tester.pumpAndSettle();
        expect(_lit(tester, last), isTrue);
        expect(_inView(tester, last), isTrue);
        await tester.sendKeyEvent(.enter);
        await tester.sendKeyEvent(.arrowDown);
        await tester.pumpAndSettle();
        expect(_lit(tester, 'Entry 0'), isTrue);
        expect(_inView(tester, 'Entry 0'), isTrue);
        for (var step = 0; step < 20; step++) {
          await tester.sendKeyEvent(.arrowDown);
          await tester.pump();
        }
        await tester.pumpAndSettle();
        expect(_lit(tester, 'Entry 20'), isTrue);
        expect(_inView(tester, 'Entry 20'), isTrue);
        await tester.sendKeyEvent(.enter);
        await tester.sendKeyEvent(.end);
        await tester.pumpAndSettle();
        expect(_inView(tester, last), isTrue);
        await tester.sendKeyEvent(.home);
        await tester.pumpAndSettle();
        await tester.sendKeyEvent(.enter);
        expect(taken, [count - 1, 20, 0]);
      });

      testWidgets('tells a screen reader how many there are and which one it '
          'reads', (tester) async {
        final semantics = tester.ensureSemantics();
        _window(tester, 500);
        await pumpApp(
          tester,
          _own([
            const MenuHeading('First'),
            ..._rows(count),
            const MenuDivider(),
            const MenuRow(label: 'Explained at length', wrap: true),
          ]),
        );
        SemanticsNode? list;
        bool visit(SemanticsNode node) {
          if (node.scrollChildCount != null) list = node;
          node.visitChildren(visit);
          return true;
        }

        tester
            .binding
            .renderViews
            .first
            .owner!
            .semanticsOwner!
            .rootSemanticsNode!
            .visitChildren(visit);
        expect(list!.scrollChildCount, count + 1);
        await tester.sendKeyEvent(.end);
        await tester.pumpAndSettle();
        for (final (label, place) in [
          ('Entry ${count - 1}', count - 1),
          if (count == 30) ('Entry 20', 20),
        ]) {
          expect(
            tester
                .widget<IndexedSemantics>(
                  find
                      .ancestor(
                        of: find.text(label),
                        matching: find.byType(IndexedSemantics),
                      )
                      .first,
                )
                .index,
            place,
          );
        }
        semantics.dispose();
      });

      testWidgets('finds the entry typed and starts at the top again', (
        tester,
      ) async {
        final taken = <int>[];
        await pumpApp(tester, _Typed(count: count, onTake: taken.add));
        await tester.sendKeyEvent(.end);
        await tester.pumpAndSettle();
        expect(_inView(tester, 'Entry ${count - 1}'), isTrue);
        expect(_inView(tester, 'Entries'), isFalse);
        expectOne(find.byType(TextField));
        await tester.enterText(find.byType(TextField), 'Entry 1');
        await tester.pumpAndSettle();
        expect(_inView(tester, 'Entries'), isTrue);
        expect(_inView(tester, 'Entry 10'), isTrue);
        await tester.sendKeyEvent(.arrowDown);
        await tester.sendKeyEvent(.enter);
        expect(taken, [10]);
      });

      for (final from in ['the top', 'the end']) {
        testWidgets('a pointer at rest leaves the first match chosen, typed '
            'from $from', (tester) async {
          final taken = <int>[];
          await pumpApp(tester, _Typed(count: count, onTake: taken.add));
          final third = tester.getCenter(find.text('Entry 2'));
          if (from == 'the end') {
            await tester.sendKeyEvent(.end);
            await tester.pumpAndSettle();
          }
          final mouse = await _mouseAt(tester, third);
          await tester.enterText(find.byType(TextField), '1');
          await tester.pumpAndSettle();
          expect(_lit(tester, 'Entry 1'), isTrue);
          expect(_lit(tester, 'Entry 11'), isFalse);
          await tester.sendKeyEvent(.enter);
          expect(taken, [1]);
          await mouse.moveBy(const Offset(0, WsMetrics.rowMenu));
          await tester.pumpAndSettle();
          expect(_lit(tester, 'Entry 12'), isTrue);
          await tester.sendKeyEvent(.enter);
          expect(taken, [1, 12]);
        });
      }
    });
  }

  testWidgets('a pointer that rested while the matches slid under it chooses '
      'as soon as it moves', (tester) async {
    await pumpApp(tester, const _Typed(count: 30));
    final third = tester.getCenter(find.text('Entry 2'));
    await tester.sendKeyEvent(.end);
    await tester.pumpAndSettle();
    final mouse = await _mouseAt(tester, third);
    await tester.enterText(find.byType(TextField), '1');
    await tester.pumpAndSettle();
    expect(_lit(tester, 'Entry 11'), isFalse);
    await mouse.moveBy(const Offset(1, 0));
    await tester.pumpAndSettle();
    expect(_lit(tester, 'Entry 11'), isTrue);
  });

  testWidgets('a pointer at rest in the Table chooser leaves the first match '
      'to Enter', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [const TextPart('Hello')]);
    final area = kit.core.areas.first.id;
    for (var index = 0; index < 6; index++) {
      kit.change(mutation(.createTable, area: area, text: 'Table $index'));
    }
    await tester.pumpAndSettle();
    final choice = pickTableChoice(
      tester.element(find.byType(AgentShell)),
      kit.workspace,
      page: kit.workspace.open.value!.page,
    );
    await tester.pumpAndSettle();
    final shown = [
      for (final table in kit.workspace.tables.value) titled(table.name),
    ];
    await _mouseAt(
      tester,
      tester.getCenter(
        inside(find.byKey(const Key('table picker')), find.text(shown[2])),
      ),
    );
    expect(_lit(tester, shown[2]), isTrue);
    await tester.enterText(find.byKey(const Key('table search')), 'T');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(titled((await choice)!.item!.name), shown.first);
  });

  testWidgets('a submenu in a long menu opens in place and its last entry '
      'comes into view', (tester) async {
    _window(tester, 500);
    final taken = <int>[];
    await pumpApp(
      tester,
      _own([
        ..._rows(100),
        MenuRow.submenu(label: 'More', submenu: _rows(60, taken.add)),
        const MenuDivider(),
        const MenuRow(label: 'After'),
      ]),
    );
    await tester.sendKeyEvent(.arrowUp);
    await tester.sendKeyEvent(.arrowRight);
    await tester.pumpAndSettle();
    for (var step = 0; step < 59; step++) {
      await tester.sendKeyEvent(.arrowDown);
      await tester.pump();
    }
    await tester.pumpAndSettle();
    expect(_inView(tester, 'Entry 59'), isTrue);
    await tester.sendKeyEvent(.enter);
    expect(taken, [59]);
    await tester.sendKeyEvent(.arrowLeft);
    await tester.pumpAndSettle();
    expect(_lit(tester, 'More'), isTrue);
    expect(_inView(tester, 'More'), isTrue);
  });

  testWidgets('a menu shows the entries, the theme and the act it was last '
      'given', (tester) async {
    final taken = <String>[];
    List<MenuEntry> entries(String act) => [
      MenuRow(label: 'Same name', onTap: () => taken.add(act)),
    ];
    await pumpApp(tester, _own(entries('old')));
    await pumpApp(tester, _own(entries('new')));
    await tester.tap(find.text('Same name'));
    expect(taken, ['new']);
    Color? ink() => tester.widget<Text>(find.text('Same name')).style!.color;
    expect(ink(), WsPalette.light.text);
    await tester.pumpWidget(
      MaterialApp(theme: liquidTheme(.dark), home: _own(entries('new'))),
    );
    await tester.pumpAndSettle();
    expect(ink(), WsPalette.dark.text);
  });
}
