import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show OpenPage;

import 'core_kit.dart';
import 'page_clipboard.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<PageViews> show(WidgetTester tester) async {
    await kit.show(tester, const [
      TextPart('Plan'),
      CodePart('let x = 1;'),
      TextPart('Later'),
    ]);
    return kit.workspace.currentPage.value!;
  }

  Future<void> shifted(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pump();
  }

  List<String> blocks() => [for (final view in kit.views) view.id];

  for (final back in [false, true]) {
    for (final block in [TablePart(expenses), const AppPart('Fitness')]) {
      testWidgets('held arrow crosses ${block.runtimeType} backwards $back', (
        tester,
      ) async {
        await kit.show(tester, [
          const TextPart('Plan'),
          block,
          const TextPart('Later'),
        ]);
        await place(tester, back ? 1 : 0, (para: 0, offset: 2));
        final arrow = back
            ? LogicalKeyboardKey.arrowUp
            : LogicalKeyboardKey.arrowDown;
        await tester.sendKeyDownEvent(arrow);
        await tester.pumpAndSettle();
        for (var i = 0; i < 6; i++) {
          await tester.sendKeyRepeatEvent(arrow);
          await tester.pump(const Duration(milliseconds: 35));
        }
        await tester.sendKeyUpEvent(arrow);
        await tester.pumpAndSettle();
        expect(editorOf(tester, back ? 0 : 1).focus.hasFocus, isTrue);
      });
    }
  }
  for (final tab in [false, true]) {
    testWidgets('return after selecting a cell then Delete, Tab $tab', (
      tester,
    ) async {
      await kit.show(tester, [
        const TextPart('Plan'),
        TablePart(expenses),
        const TextPart('Later'),
      ]);
      await tester.tap(
        find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
      );
      await tester.pumpAndSettle();
      await tester.tapAt(tester.getCenter(section(0)));
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).focus.hasFocus, isTrue);
      expect(editorOf(tester, 0).caret.offset, 4);
      await tester.sendKeyEvent(tab ? .tab : .arrowDown);
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(.delete);
      await tester.pumpAndSettle();
      expect(kit.applied(.setCell), isEmpty);
      expect(find.text('Groceries'), findsOneWidget);
    });
  }

  for (final backwards in [false, true]) {
    testWidgets(
      'vertical arrow reaches the adjacent Table (backwards $backwards)',
      (tester) async {
        await kit.show(tester, [
          const TextPart('Plan'),
          TablePart(expenses),
          TextPart('Later ' * 1600),
        ]);
        await place(tester, backwards ? 1 : 0, (para: 0, offset: 2));
        final scroll = Scrollable.of(tester.element(section(0))).position;
        scroll.jumpTo(20);
        await tester.pump();
        await tester.sendKeyEvent(backwards ? .arrowUp : .arrowDown);
        await tester.pump();
        expect(scroll.pixels, 20);
        expect(
          kit.inTable(find.byType(Focus)).evaluate(),
          contains(FocusManager.instance.primaryFocus!.context),
        );
      },
    );
  }

  for (final cancel in ['none', 'key', 'click', 'Page']) {
    testWidgets('Tab to an unbuilt Table (interruption $cancel)', (
      tester,
    ) async {
      final long = 'words ' * 1600;
      await kit.show(tester, [TextPart(long), TablePart(expenses)]);
      await place(tester, 0, (para: 0, offset: long.length));
      final views = kit.workspace.currentPage.value!;
      final table = blocks().last;
      expect(views.placedViews, isNot(contains(table)));
      await tester.sendKeyEvent(.tab);
      if (cancel == 'key') await tester.sendKeyEvent(.arrowLeft);
      if (cancel == 'click') await tester.tapAt(const Offset(700, 400));
      if (cancel == 'Page') {
        final area = kit.core.areas.single.id;
        final other = kit
            .change(mutation(.createPage, area: area, text: 'Other'))
            .page!;
        kit.workspace.open.value = OpenPage(area, other);
      }
      await tester.pumpAndSettle();
      if (cancel == 'Page') {
        expect(kit.workspace.currentPage.value?.page, isNot(kit.page));
        expect(find.byKey(const Key('table grid')), findsNothing);
      } else if (cancel != 'none') {
        expect(editorOf(tester, 0).focus.hasFocus, isTrue);
      } else {
        final grid = find.byKey(const Key('table grid'));
        expect(tester.widget<Focus>(grid).focusNode!.hasPrimaryFocus, isTrue);
        expect(grid.hitTestable(), findsOneWidget);
        await key(tester, .delete);
        expect(kit.applied(.setCell), isEmpty);
      }
    });
  }

  for (final backwards in [false, true]) {
    testWidgets('Tab reveals an offscreen App (backwards $backwards)', (
      tester,
    ) async {
      final long = 'words ' * 1600;
      const fitness = AppPart('Fitness');
      await kit.show(tester, [
        if (backwards) fitness,
        TextPart(long),
        if (!backwards) fitness,
      ]);
      await place(tester, 0, (para: 0, offset: backwards ? 0 : long.length));
      final views = kit.workspace.currentPage.value!;
      final app = backwards ? blocks().first : blocks().last;
      if (backwards) {
        await tester.pumpAndSettle();
        final scroll = Scrollable.of(tester.element(section(0))).position;
        scroll.jumpTo(scroll.maxScrollExtent);
        await tester.pumpAndSettle();
      }
      expect(
        find.byKey(Key('flow $app'), skipOffstage: backwards),
        findsNothing,
      );
      if (backwards) {
        await shifted(tester, .tab);
      } else {
        await tester.sendKeyEvent(.tab);
      }
      await tester.pumpAndSettle();
      expect(views.selected.value, app);
      expect(find.byKey(Key('flow $app')).hitTestable(), findsOneWidget);
    });
  }

  testWidgets('Shift+Tab leaves the Section below a Table', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('Later')]);
    await place(tester, 0, (para: 0, offset: 0));
    await shifted(tester, .tab);
    expect(
      tester
          .widget<Focus>(find.byKey(const Key('table grid')))
          .focusNode!
          .hasPrimaryFocus,
      isTrue,
    );
    await tester.pumpAndSettle();
    await shifted(tester, .tab);
    await tester.pumpAndSettle();
    expect(
      kit.inTable(find.byType(Focus)).evaluate(),
      contains(FocusManager.instance.primaryFocus!.context),
    );
  });

  testWidgets(
    '⇧↓ past a Section’s end takes the next Blocks whole, and ⌫ removes them as one Action',
    (tester) async {
      await kit.show(tester, const [
        TextPart('Plan'),
        CodePart('let x = 1;'),
        TextPart('Later'),
      ]);
      final views = kit.workspace.currentPage.value!;
      final ids = blocks();
      await place(tester, 0, (para: 0, offset: 4));
      await shifted(tester, .arrowDown);
      expect(views.blockRange.value, (anchor: ids[0], extent: ids[1]));
      await key(tester, .backspace);
      await tester.pumpAndSettle();
      expect(kit.core.sectionsOf(kit.page), [
        ['Later'],
      ]);
      expect(views.blockRange.value, isNull);
    },
  );

  testWidgets('arranged Blocks show the entire range before Delete', (
    tester,
  ) async {
    await show(tester);
    final ids = blocks();
    for (final column in [0, 6]) {
      kit.change(
        mutation(
          .setTile,
          page: kit.page,
          view: ids[column ~/ 6],
          tile: Tile(column: column, span: 6),
        ),
      );
    }
    await tester.pumpAndSettle();
    await place(tester, 0, (para: 0, offset: 4));
    await shifted(tester, .arrowDown);
    for (final id in ids) {
      final marked = find.descendant(
        of: find.byKey(ValueKey(id)),
        matching: find.byWidgetPredicate(
          (w) => w is ColoredBox && w.color == WsPalette.light.selected,
        ),
      );
      expect(marked, id == ids.last ? findsNothing : findsOneWidget);
    }
    await tester.sendKeyEvent(.delete);
    await tester.pumpAndSettle();
    expect(blocks(), [ids.last]);
  });

  testWidgets('⌘C copies the whole range as Markdown', (tester) async {
    await show(tester);
    final written = <String>[];
    pageClipboard((value) => written.add(value.text!));
    await place(tester, 0, (para: 0, offset: 4));
    await shifted(tester, .arrowDown);
    await shifted(tester, .arrowDown);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pump();
    expect(written, ['Plan\n\n```\nlet x = 1;\n```\n\nLater\n']);
  });
}
