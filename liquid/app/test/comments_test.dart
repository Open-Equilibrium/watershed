import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/links/thread_link.dart';

import 'comments_kit.dart';
import 'core_kit.dart';

final _write = find.byKey(const Key('write comment'));

Finder _inBox(Finder box) =>
    find.descendant(of: box, matching: find.byType(TextField));

Future<void> _say(WidgetTester tester, Finder box, String text) async {
  await tester.enterText(_inBox(box), text);
  await tester.pump();
  await tester.tap(
    find.descendant(of: box, matching: find.byTooltip(_label(text))).first,
  );
  await tester.pumpAndSettle();
}

String _label(String text) => text.startsWith('Answer') ? 'Answer' : 'Comment';

String _shown(WidgetTester tester, String key) =>
    tester.widget<Text>(find.byKey(Key(key))).data!;

Future<void> _choose(WidgetTester tester, String id, String entry) async {
  await tester.tap(find.byKey(ValueKey('comment menu $id')));
  await tester.pumpAndSettle();
  await tester.tap(find.byKey(Key(entry)));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('sending a long comment keeps the composer in view', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, 't1');
    await openComments(tester);
    await _say(tester, _write, 'Line\n' * 40);
    expect(_inBox(_write).hitTestable(), findsOneWidget);
    expect(find.textContaining('Enter to send'), findsOneWidget);
  });

  testWidgets('Linked from folds, remembers and opens the linking comment', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final target = kit.pageOf('t1');
    final from = kit.pageOf('t2');
    await kit.openRow(tester, 't1');
    final heading = find.text('Linked from');
    expect(heading, findsNothing);
    final text = 'Use [these prices](liquid://page/$target).';
    final id = kit.comment(from, text);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 150));
    await tester.pumpAndSettle();
    final sentence = find.text('Use these prices.', findRichText: true);
    expect(sentence, findsNothing);
    await tester.tap(heading);
    await tester.pumpAndSettle();
    expect(find.text('Comments'), findsNothing);
    expect(_write, findsNothing);
    await tester.tap(sentence);
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.page, from);
    expect(find.byKey(ValueKey('comment menu $id')), findsOneWidget);
    expect(kit.commentsOn(from).single.text, text);
    await tester.tap(find.text('these prices'));
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.page, target);
    expect(sentence, findsOneWidget);
  });

  testWidgets(
    'a comment on a row shows on its Page, in the header and on its card',
    (tester) async {
      final kit = CommentKit();
      await kit.showTickets(tester);
      await kit.openRow(tester, 't1');
      expect(find.text('Comments'), findsNothing);
      expect(find.byKey(const Key('comments in header')), findsNothing);
      await openComments(tester);
      expect(find.text('Comments'), findsOneWidget);

      await _say(tester, _write, 'Which separator?');
      final page = kit.pageOf('t1');
      final asked = kit.commentsOn(page).single;
      expect(asked.text, 'Which separator?');
      expect(find.text('Which separator?'), findsOneWidget);
      expect(
        tester.widget<TextField>(_inBox(_write)).controller!.text,
        isEmpty,
      );
      expect(_shown(tester, 'comments in header'), '1');
      expect(kit.core.rowsOf(kit.tickets).first.page, isFalse);

      kit.byAgent(page, 'Comma, as in the last export.', answers: asked.id);
      await tester.pumpAndSettle();
      expect(_shown(tester, 'open comments'), '2');

      kit.workspace.openTable(kit.tickets);
      await tester.pumpAndSettle();
      expect(find.byTooltip('2 open comments'), findsOneWidget);
    },
  );

  testWidgets(
    'an answer stands below its comment and goes with it when resolved',
    (tester) async {
      final kit = CommentKit();
      await kit.showTickets(tester);
      final page = kit.pageOf('t1');
      final first = kit.comment(page, 'First');
      kit.comment(page, 'Second');
      await kit.openRow(tester, 't1');
      await tester.tap(find.byKey(ValueKey('answer comment $first')));
      await tester.pumpAndSettle();
      final box = find.byKey(ValueKey('answer $first'));
      expect(
        tester.getTopLeft(box).dy,
        lessThan(tester.getTopLeft(find.text('Second')).dy),
      );
      await _say(tester, box, 'Answer to the first');
      expect(box, findsNothing);
      final answer = tester.getTopLeft(find.text('Answer to the first'));
      expect(answer.dy, lessThan(tester.getTopLeft(find.text('Second')).dy));
      expect(answer.dx, greaterThan(tester.getTopLeft(find.text('First')).dx));

      await tester.tap(find.byKey(ValueKey('resolve comment $first')));
      await tester.pumpAndSettle();
      expect(find.text('First'), findsNothing);
      expect(find.text('Answer to the first'), findsNothing);
      expect(_shown(tester, 'open comments'), '1');

      await tester.tap(find.text('1 resolved'));
      await tester.pumpAndSettle();
      expect(find.text('Answer to the first'), findsOneWidget);
      await tester.tap(find.byKey(ValueKey('resolve comment $first')));
      await tester.pumpAndSettle();
      expect(_shown(tester, 'open comments'), '3');
      expect(find.textContaining('resolved'), findsNothing);
    },
  );

  testWidgets('a comment being answered stays when an agent resolves it', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    final asked = kit.comment(page, 'Which separator?');
    kit.core.allowAgent();
    await kit.openRow(tester, 't1');
    await tester.tap(find.byKey(ValueKey('answer comment $asked')));
    await tester.pumpAndSettle();
    final box = find.byKey(ValueKey('answer $asked'));
    await tester.enterText(_inBox(box), 'Answer in progress');
    kit.core.agent('comment resolve', {'comment': asked});
    await tester.pumpAndSettle();
    expect(kit.commentsOn(page).single.resolved, isTrue);
    expect(find.text('Which separator?'), findsOneWidget);
    await _say(tester, box, 'Answer after all');
    expect(kit.commentsOn(page).map((comment) => comment.resolved), [
      false,
      false,
    ]);
  });

  testWidgets("an agent's answer leaves the caret where it is", (tester) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    final asked = kit.comment(page, 'Which separator?');
    await kit.openRow(tester, 't1');
    await tester.tap(find.byKey(ValueKey('answer comment $asked')));
    await tester.pumpAndSettle();
    final field = find.descendant(
      of: find.byKey(ValueKey('answer $asked')),
      matching: find.byType(EditableText),
    );
    const typed = TextEditingValue(
      text: 'A comma, I think',
      selection: .collapsed(offset: 7),
      composing: TextRange(start: 2, end: 7),
    );
    await tester.showKeyboard(field);
    tester.testTextInput.updateEditingValue(typed);
    await tester.pump();
    final before = tester.state<EditableTextState>(field);
    expect(before.textEditingValue, typed);
    kit.byAgent(page, 'Comma, as in the last export.', answers: asked);
    await tester.pumpAndSettle();
    expect(find.text('Comma, as in the last export.'), findsOneWidget);
    final after = tester.state<EditableTextState>(field);
    expect(after, same(before));
    expect(after.textEditingValue, typed);
    expect(after.widget.focusNode.hasFocus, isTrue);
  });

  testWidgets('only an own comment can be edited, every one can be deleted', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    final mine = kit.comment(page, 'Mine');
    final theirs = kit.byAgent(page, 'Theirs');
    await kit.openRow(tester, 't1');
    await _choose(tester, mine, 'edit comment');
    final box = find.byKey(ValueKey('edit $mine'));
    await tester.enterText(_inBox(box), 'Mine, now better');
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.enter);
    await tester.sendKeyUpEvent(.meta);
    await tester.pumpAndSettle();
    expect(find.text('Mine, now better'), findsOneWidget);
    expect(find.textContaining('edited'), findsOneWidget);

    await tester.tap(find.byKey(ValueKey('comment menu $theirs')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('edit comment')), findsNothing);
    await tester.tap(find.byKey(const Key('delete comment')));
    await tester.pumpAndSettle();
    expect(find.text('Theirs'), findsNothing);
  });

  testWidgets('a comment on a new Page stores the Page first', (tester) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    kit.workspace.newPage(kit.core.areas.first.id);
    await tester.pumpAndSettle();
    final page = kit.workspace.open.value!.page;
    expect(kit.workspace.unsaved.holds(page), isTrue);
    await openComments(tester);
    await _say(tester, _write, 'A first thought');
    expect(kit.workspace.unsaved.holds(page), isFalse);
    expect(kit.commentsOn(page).single.text, 'A first thought');
    expect(find.text('A first thought'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an unsent comment waits on its Page', (tester) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, 't1');
    await openComments(tester);
    await tester.enterText(_inBox(_write), 'Half a thought');
    await tester.sendKeyEvent(.escape);
    await kit.openRow(tester, 't2');
    expect(_write, findsNothing);
    await kit.openRow(tester, 't1');
    expect(find.text('Half a thought'), findsOneWidget);
  });

  testWidgets('reading above a focused comment survives growth and resize', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.show(tester, [TextPart('Read this\n' * 90)]);
    await openComments(tester);
    final scroll = Scrollable.of(tester.element(_write)).position;
    final end = scroll.maxScrollExtent;
    final focus = tester.widget<TextField>(_inBox(_write)).focusNode!;
    scroll.jumpTo(200);
    await tester.pumpAndSettle();
    expect(focus.hasFocus, isTrue);
    kit.change(mutation(.addSection, page: kit.page, text: 'More\n' * 10));
    await tester.pumpAndSettle();
    expect(scroll.maxScrollExtent, greaterThan(end));
    expect(scroll.pixels, 200);
    await tester.binding.setSurfaceSize(const Size(400, 360));
    await tester.pumpAndSettle();
    expect(scroll.pixels, 200);
  });

  testWidgets('an empty comment box closes when it is left', (tester) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, 't1');
    final semantics = tester.ensureSemantics();
    expect(
      tester.getSemantics(find.bySemanticsLabel('Open the comments')),
      isSemantics(label: 'Open the comments', isButton: true),
    );
    semantics.dispose();
    Focus.of(
      tester.element(
        find.descendant(of: commentsButton, matching: find.byType(Icon)),
      ),
    ).requestFocus();
    await tester.pump();
    final button = FocusManager.instance.primaryFocus;
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(_inBox(_write)).focusNode!.hasFocus,
      isTrue,
    );
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(_write, findsNothing);
    expect(FocusManager.instance.primaryFocus, button);

    await openComments(tester);
    final binding = tester.binding;
    binding.handleAppLifecycleStateChanged(.inactive);
    await tester.pumpAndSettle();
    binding.handleAppLifecycleStateChanged(.resumed);
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(_inBox(_write)).focusNode!.hasFocus,
      isTrue,
    );
    final press = await tester.startGesture(
      tester.getCenter(find.byKey(const Key('page end'))),
      kind: PointerDeviceKind.mouse,
    );
    await tester.pumpAndSettle();
    expect(_write, findsOneWidget);
    await press.up();
    await tester.pumpAndSettle();
    expect(_write, findsNothing);
  });

  testWidgets('resolved comments wait behind the button in the header', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    final done = kit.comment(page, 'Done');
    await kit.openRow(tester, 't1');
    await tester.tap(find.byKey(ValueKey('resolve comment $done')));
    await tester.pumpAndSettle();
    expect(find.text('Comments'), findsNothing);
    await openComments(tester);
    await tester.tap(find.text('1 resolved'), kind: PointerDeviceKind.mouse);
    await tester.pumpAndSettle();
    expect(find.text('Done'), findsOneWidget);
  });

  testWidgets("an agent's comment opens its thread", (tester) async {
    final asked = <String?>[];
    void listen() => asked.add(askedLink.value);
    askedLink.addListener(listen);
    addTearDown(() => askedLink.removeListener(listen));
    final kit = CommentKit();
    await kit.showTickets(tester);
    kit
      ..comment(kit.pageOf('t1'), 'Mine')
      ..byAgent(kit.pageOf('t1'), 'Done', host: 'host-1');
    await kit.openRow(tester, 't1');
    await tester.tap(find.text('Open thread'));
    expect(parseThreadLink(asked.first!), (
      environment: 'host-1',
      thread: 'thread-1',
      message: null,
    ));
  });
}
