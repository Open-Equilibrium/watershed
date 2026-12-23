import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/links/thread_link.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart' show person;
import 'row_pages_kit.dart';

const _tide = BridgeActor(kind: .agent, id: 'tide');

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
      final kit = TicketKit();
      await kit.showTickets(tester);
      await kit.openRow(tester, kit.tickets, 't1');
      expect(find.text('Comments'), findsOneWidget);
      expect(find.byKey(const Key('comments in header')), findsNothing);

      await _say(tester, _write, 'Which separator?');
      final page = kit.pageOf('t1');
      final asked = kit.fake.comments[page]!.single;
      expect(asked.text, 'Which separator?');
      expect(find.text('Which separator?'), findsOneWidget);
      expect(
        tester.widget<TextField>(_inBox(_write)).controller!.text,
        isEmpty,
      );
      expect(_shown(tester, 'comments in header'), '1');
      expect(kit.fake.rowWritten('t1'), isFalse);

      kit.fake.comment(
        page,
        'Comma, as in the last export.',
        author: _tide,
        answers: asked.id,
        host: 'host-1',
        thread: 'thread-1',
      );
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
      final kit = TicketKit();
      await kit.showTickets(tester);
      final page = kit.pageOf('t1');
      kit.fake
        ..comment(page, 'First', author: person, id: 'c1')
        ..comment(page, 'Second', author: person, id: 'c2');
      await kit.openRow(tester, kit.tickets, 't1');
      await tester.tap(find.byKey(const ValueKey('answer comment c1')));
      await tester.pumpAndSettle();
      final box = find.byKey(const ValueKey('answer c1'));
      expect(
        tester.getTopLeft(box).dy,
        lessThan(tester.getTopLeft(find.text('Second')).dy),
      );
      await _say(tester, box, 'Answer to the first');
      expect(box, findsNothing);
      final answer = tester.getTopLeft(find.text('Answer to the first'));
      expect(answer.dy, lessThan(tester.getTopLeft(find.text('Second')).dy));
      expect(answer.dx, greaterThan(tester.getTopLeft(find.text('First')).dx));

      await tester.tap(find.byKey(const ValueKey('resolve comment c1')));
      await tester.pumpAndSettle();
      expect(find.text('First'), findsNothing);
      expect(find.text('Answer to the first'), findsNothing);
      expect(_shown(tester, 'open comments'), '1');

      await tester.tap(find.text('1 resolved'));
      await tester.pumpAndSettle();
      expect(find.text('Answer to the first'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('resolve comment c1')));
      await tester.pumpAndSettle();
      expect(_shown(tester, 'open comments'), '3');
      expect(find.textContaining('resolved'), findsNothing);
    },
  );

  testWidgets('a narrow header keeps its buttons and shortens the names', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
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
    final kit = TicketKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    kit.fake
      ..comment(page, 'Which separator?', author: person, id: 'c1')
      ..comment(
        page,
        'A semicolon.',
        author: const BridgeActor(kind: .agent, id: 'gone'),
        answers: 'c1',
      );
    await kit.openRow(tester, kit.tickets, 't1');
    await tester.binding.setSurfaceSize(const Size(860, 900));
    await tester.pumpAndSettle();
    final name = tester.renderObject<RenderParagraph>(find.text('An agent'));
    expect(name.didExceedMaxLines, isFalse);
  });

  testWidgets('only an own comment can be edited, every one can be deleted', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    kit.fake
      ..comment(page, 'Mine', author: person, id: 'c1')
      ..comment(page, 'Theirs', author: _tide, id: 'c2');
    await kit.openRow(tester, kit.tickets, 't1');
    await _choose(tester, 'c1', 'edit comment');
    final box = find.byKey(const ValueKey('edit c1'));
    await tester.enterText(_inBox(box), 'Mine, now better');
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.enter);
    await tester.sendKeyUpEvent(.meta);
    await tester.pumpAndSettle();
    expect(find.text('Mine, now better'), findsOneWidget);
    expect(find.textContaining('edited'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('comment menu c2')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('edit comment')), findsNothing);
    await tester.tap(find.byKey(const Key('delete comment')));
    await tester.pumpAndSettle();
    expect(find.text('Theirs'), findsNothing);
  });

  testWidgets('an unsent comment waits on its Page', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    await tester.enterText(_inBox(_write), 'Half a thought');
    await kit.openRow(tester, kit.tickets, 't2');
    expect(tester.widget<TextField>(_inBox(_write)).controller!.text, isEmpty);
    await kit.openRow(tester, kit.tickets, 't1');
    expect(find.text('Half a thought'), findsOneWidget);
  });

  testWidgets("an agent's comment opens its thread", (tester) async {
    final asked = <String?>[];
    void listen() => asked.add(askedLink.value);
    askedLink.addListener(listen);
    addTearDown(() => askedLink.removeListener(listen));
    final kit = TicketKit();
    await kit.showTickets(tester);
    kit.fake
      ..comment(kit.pageOf('t1'), 'Mine', author: person, id: 'c1')
      ..comment(
        kit.pageOf('t1'),
        'Done',
        author: _tide,
        id: 'c2',
        host: 'host-1',
        thread: 'thread-1',
      );
    await kit.openRow(tester, kit.tickets, 't1');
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
    final kit = TicketKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    for (var at = 0; at < 40; at++) {
      kit.fake.comment(page, 'Comment $at', author: person, id: 'c$at');
    }
    await kit.workspace.apply(
      mutation(.resolveComment, page: page, comment: 'c30', on: true),
    );
    await kit.workspace.openPageById(page);
    kit.workspace.commentReveal.value = (page: page, comment: 'c30');
    await tester.pumpAndSettle();
    expect(find.text('Comment 30').hitTestable(), findsOneWidget);
  });

  testWidgets('the header leads to the place to write', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    await tester.tap(find.byTooltip('Go to the comments'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(_inBox(_write)).focusNode!.hasFocus,
      isTrue,
    );
  });
}
