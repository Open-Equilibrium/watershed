import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/section_block.dart';
import 'package:liquid/src/rust/api/history.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  List<BridgeView> views() => kit.views;

  Future<void> section(WidgetTester tester) => kit.show(tester, [
    const TextPart('Plan'),
    const TextPart('Five days in Lisbon'),
    const CodePart('x'),
    const TextPart('Ideas'),
  ]);

  Finder handle(BridgeView view) => find.byKey(Key('handle ${view.id}'));

  Finder text(int index) => find.byType(SectionBlock).at(index);

  TestGesture? pointer;

  Future<TestGesture> hover(WidgetTester tester, Finder finder) async {
    var mouse = pointer;
    if (mouse == null) {
      mouse = pointer = await tester.createGesture(kind: .mouse);
      await mouse.addPointer(location: tester.getCenter(finder));
      addTearDown(() async {
        await mouse!.removePointer();
        pointer = null;
      });
    } else {
      await mouse.moveTo(tester.getCenter(finder));
    }
    await tester.pumpAndSettle();
    return mouse;
  }

  Finder slot(BridgeView view) => find.byKey(ValueKey(view.id));

  Future<TestGesture> reach(WidgetTester tester, BridgeView view) async {
    final mouse = await hover(tester, slot(view));
    await mouse.moveTo(tester.getCenter(handle(view)));
    await tester.pumpAndSettle();
    return mouse;
  }

  Future<void> dragTo(WidgetTester tester, BridgeView view, Offset to) async {
    final mouse = await reach(tester, view);
    await mouse.down(tester.getCenter(handle(view)));
    await mouse.moveBy(const Offset(0, -20));
    await tester.pump();
    await mouse.moveTo(to);
    await tester.pump();
    await mouse.up();
    await tester.pumpAndSettle();
  }

  Future<void> chord(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  Future<void> select(WidgetTester tester, BridgeView view) async {
    await reach(tester, view);
    await tap(tester, handle(view));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
  }

  testWidgets('a finger tap exposes a working Block handle', (tester) async {
    await section(tester);
    final code = views()[2];
    await tester.tap(slot(code));
    await tester.pumpAndSettle();
    await tap(tester, handle(code));
    expectOne(find.byKey(const Key('block history')));
  });

  testWidgets('a selected handle stays inside the Page viewport', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Plan'), TextPart('Line\n' * 100)]);
    final first = views().first;
    await select(tester, first);
    final scroll = Scrollable.of(tester.element(slot(first)));
    final top = tester.getTopLeft(find.byWidget(scroll.widget)).dy;
    scroll.position.jumpTo(tester.getCenter(handle(first)).dy - top + 8);
    await tester.pumpAndSettle();
    expectNone(handle(first).hitTestable());
  });

  List<String> order() => [for (final view in views()) view.id];

  testWidgets('dragging the handle moves the Block between others in Page '
      'order', (tester) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    await dragTo(
      tester,
      code,
      tester.getRect(text(0)).topCenter + const Offset(0, 2),
    );
    expect(order(), [code.id, plan.id, days.id, ideas.id]);
  });

  Future<void> menuKey(WidgetTester tester) async {
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.f10);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
    await key(tester, .home);
    await key(tester, .arrowRight);
  }

  List<BridgeParagraph> stored(BridgeView view) =>
      kit.core.ask(.section, page: kit.page, block: view.block).section;

  Future<void> selectThree(WidgetTester tester) async {
    await place(tester, 0, (para: 0, offset: 4));
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.arrowDown);
    await tester.sendKeyEvent(.arrowDown);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pump();
    await reach(tester, views()[1]);
    await tap(tester, handle(views()[1]));
  }

  testWidgets('the handle turns or deletes every selected Block in one step', (
    tester,
  ) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    final ids = order();
    await selectThree(tester);
    await tap(tester, find.text('Turn into'));
    await tap(tester, find.text('Heading 2'));
    expect(order(), ids);
    expect(
      [
        for (final view in [plan, days, code, ideas]) stored(view).single.style,
      ],
      <BridgeTextStyle>[.heading2, .heading2, .heading2, .paragraph],
    );
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(stored(plan).single.style, BridgeTextStyle.paragraph);
    expect(views()[2].kind, BridgeBlockKind.code);
    await selectThree(tester);
    await tap(tester, find.text('Delete'));
    expect(order(), [ideas.id]);
  });

  testWidgets('from the text only the lines of the selection turn, and what '
      'would lose something is refused', (tester) async {
    await kit.show(tester, const [TextPart('Plan\nBudget\nIdeas')]);
    final block = views().single;
    await place(tester, 0, (para: 1, offset: 0));
    await menuKey(tester);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    BridgeTextStyle style(int line) => stored(block)[line].style;
    expect(
      [for (var line = 0; line < 3; line++) style(line)],
      <BridgeTextStyle>[.paragraph, .heading1, .paragraph],
    );
    editorOf(tester, 0)
      ..select((para: 1, offset: 0), (para: 1, offset: 6))
      ..toggle(.bold);
    await tester.pumpAndSettle();
    await menuKey(tester);
    expect(
      tester.getSemantics(find.text('Heading 1')),
      isSemantics(isSelected: true),
    );
    await tap(tester, find.text('Code'));
    expect(stored(block), hasLength(3));
    await tap(tester, find.text('Quote'));
    expect(style(1), BridgeTextStyle.quote);
    expect(stored(block)[1].runs.single.marks.single.kind, BridgeMarkKind.bold);
  });

  testWidgets('a whole text turned into Code by keyboard and back keeps the '
      'Block and the caret in it', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    final view = views().single;
    String code() =>
        kit.core.ask(.code, page: kit.page, block: view.block).text!;
    await place(tester, 0, (para: 0, offset: 0));
    await menuKey(tester);
    await tap(tester, find.text('Code'));
    expect(order(), [view.id]);
    expect(code(), 'Plan');
    await typeIn(tester, 'A ');
    expect(code(), 'A Plan');
    await menuKey(tester);
    await key(tester, .enter);
    expect(order(), [view.id]);
    expect(stored(view).single.runs.single.text, 'A Plan');
    await typeIn(tester, 'B ');
    expect(stored(view).single.runs.single.text, 'B A Plan');
  });

  Iterable<String?> historyAsked() => kit.core
      .called('history')
      .map((args) => (args['asked'] as BridgeEntryQuery).block);

  testWidgets('Block history opens History for that Block only', (
    tester,
  ) async {
    await section(tester);
    final code = views()[2];
    await reach(tester, code);
    await tap(tester, handle(code));
    await tap(tester, find.byKey(const Key('block history')));
    expect(find.byKey(const Key('history')), findsOneWidget);
    expect(historyAsked(), contains(code.block));
    expect(find.byKey(const Key('filter block')), findsOneWidget);
    await tester.tap(find.byKey(const Key('filter block')));
    await tester.pumpAndSettle();
    expect(historyAsked().last, isNull);
  });

  testWidgets('⌘⇧↑↓ move a selected Block past a whole Section; ⌫ removes '
      'the Block', (tester) async {
    await section(tester);
    final [plan, days, code, ideas] = views();
    await select(tester, code);
    await chord(tester, .arrowDown);
    expect(order(), [plan.id, days.id, ideas.id, code.id]);
    await chord(tester, .arrowUp);
    expect(order(), [plan.id, days.id, code.id, ideas.id]);
    await key(tester, .backspace);
    expect(order(), isNot(contains(code.id)));
    expect(
      kit.texts,
      containsAllInOrder(['Plan', 'Five days in Lisbon', 'Ideas']),
    );
  });
}
