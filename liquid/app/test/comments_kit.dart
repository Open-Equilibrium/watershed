import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/comment.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/session/session_state.dart';

import 'core_kit.dart';

BridgeRow _ticket(String id, String title) =>
    rowWith(id, {'title': cell(.text, text: title)});

final commentsButton = find.byKey(const Key('go to comments'));

Future<void> openComments(WidgetTester tester) async {
  await tester.tap(commentsButton);
  await tester.pumpAndSettle();
}

class CommentKit() extends CoreKit {
  this : super(statusBar: true);

  String get tickets => blockAt(0);

  Future<void> showTickets(WidgetTester tester, {SessionState? session}) =>
      show(tester, [
        TablePart(
          [
            _ticket('t1', 'CSV export breaks'),
            _ticket('t2', 'Quotes are lost'),
          ],
          fields: const [
            BridgeField(
              id: 'title',
              name: 'Title',
              kind: .text,
              options: [],
              formula: '',
            ),
          ],
        ),
      ], session: session);

  String pageOf(String row) =>
      core.ask(.rowPage, block: tickets, row: id(row)).rowPage!.page;

  Future<void> openRow(WidgetTester tester, String row) async {
    await workspace.openRow(tickets, id(row));
    await tester.pumpAndSettle();
  }

  List<BridgeComment> commentsOn(String page) =>
      core.ask(.comments, page: page).comments!.comments;

  String comment(String page, String text) =>
      change(mutation(.addComment, page: page, text: text)).comment!;

  String byAgent(
    String page,
    String text, {
    String? answers,
    String? profile,
    String host = 'desk',
    String thread = 'thread-1',
  }) {
    final (command, on) = answers == null
        ? ('comment add', {'page': page})
        : ('comment reply', {'comment': answers});
    core.allowAgent(host: host, thread: thread, profile: profile);
    final made = core.agent(
      command,
      {...on, 'text': text},
      host: host,
      thread: thread,
      profile: profile,
    );
    return (made as Map)['comment'] as String;
  }
}
