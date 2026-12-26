import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/links/thread_link.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'comments_kit.dart';
import 'focus_kit.dart';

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
  testWidgets(
    'a comment on a row shows on its Page, in the header and on its card',
    (tester) async {
      final kit = CommentKit();
      await kit.showTickets(tester);
      await kit.openRow(tester, 't1');
      expect(find.text('Comments'), findsOneWidget);
      expect(find.byKey(const Key('comments in header')), findsNothing);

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
      await holdFocus(tester);
      await tester.tap(find.byKey(ValueKey('answer comment $first')));
      await tester.pumpAndSettle();
      final box = find.byKey(ValueKey('answer $first'));
      final field = inside(box, find.byType(TextField));
      expect(textIn(tester, field).focus.hasPrimaryFocus, isTrue);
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

  testWidgets('a narrow header keeps its buttons and shortens the names', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, 't1');
    final header = find.byKey(const Key('page-header'));
    final arrange = find.descendant(of: header, matching: find.text('Arrange'));
    expect(arrange, findsOneWidget);
    await tester.binding.setSurfaceSize(const Size(700, 900));
    await tester.pumpAndSettle();
    expect(tester.getSize(header).width, lessThan(400));
    expect(arrange, findsNothing);
    expect(
      find.descendant(of: header, matching: find.byTooltip('Arrange')),
      findsOneWidget,
    );
  });

  testWidgets('a narrow Page shows who answered in full', (tester) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    final asked = kit.comment(page, 'Which separator?');
    kit.byAgent(page, 'A semicolon.', answers: asked, profile: 'gone');
    await kit.openRow(tester, 't1');
    await tester.binding.setSurfaceSize(const Size(860, 900));
    await tester.pumpAndSettle();
    final name = tester.renderObject<RenderParagraph>(find.text('An agent'));
    expect(name.didExceedMaxLines, isFalse);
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
    await holdFocus(tester);
    await _choose(tester, mine, 'edit comment');
    final box = find.byKey(ValueKey('edit $mine'));
    await typeAtOnce(tester, _inBox(box), 'Mine, now better');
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
    await tester.enterText(_inBox(_write), 'Half a thought');
    await kit.openRow(tester, 't2');
    expect(tester.widget<TextField>(_inBox(_write)).controller!.text, isEmpty);
    await kit.openRow(tester, 't1');
    expect(find.text('Half a thought'), findsOneWidget);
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

  testWidgets('a found comment opens its Page there, a resolved one too', (
    tester,
  ) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    final comments = [
      for (var at = 0; at < 40; at++) kit.comment(page, 'Comment $at'),
    ];
    await kit.workspace.apply(
      mutation(.resolveComment, page: page, comment: comments[30], on: true),
    );
    await kit.workspace.openPageById(page);
    kit.workspace.commentReveal.value = (page: page, comment: comments[30]);
    await tester.pumpAndSettle();
    expect(find.text('Comment 30').hitTestable(), findsOneWidget);
  });

  testWidgets('the header leads to the place to write', (tester) async {
    final kit = CommentKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    for (var at = 0; at < 40; at++) {
      kit.comment(page, 'Comment $at');
    }
    await kit.openRow(tester, 't1');
    await tester.tap(find.byTooltip('Go to the comments'));
    final field = find.descendant(
      of: find.byKey(const Key('write comment'), skipOffstage: false),
      matching: find.byType(TextField, skipOffstage: false),
      skipOffstage: false,
    );
    bool writes() => tester.widget<TextField>(field).focusNode!.hasFocus;
    await tester.pump();
    expect(writes(), isTrue);
    await tester.pumpAndSettle();
    expect(writes(), isTrue);
    expect(_inBox(_write).hitTestable(), findsOneWidget);
  });
}
