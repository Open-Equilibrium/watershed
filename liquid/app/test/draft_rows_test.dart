import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/draft_rows.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Finder _row(String text) =>
    find.descendant(of: find.byType(DraftRows), matching: find.text(text));

void main() {
  Future<ChatBench> showDrafts(WidgetTester tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [threadOf('one', title: 'Fix login')],
    );
    await bench.type('Plan the release\nwith all steps');
    bench.state.newSession(start: (address: null, root: '/work/web'));
    await tester.pumpAndSettle();
    await bench.type('Build the page');
    await bench.open('one');
    return bench;
  }

  testWidgets('unsent drafts are listed above the threads and open again', (
    tester,
  ) async {
    final bench = await showDrafts(tester);
    expectOne(_row('Plan the release'));
    expectOne(_row('acme-api'));
    expectOne(_row('web'));
    expect(
      tester.getTopLeft(_row('Build the page')).dy,
      lessThan(tester.getTopLeft(_row('Plan the release')).dy),
    );

    await tap(tester, _row('Plan the release'));
    expect(bench.draft.text, 'Plan the release\nwith all steps');
    expectOne(_row('Plan the release'));
    await bench.type('Plan it all');
    expectOne(_row('Plan the release'));

    await bench.press(LogicalKeyboardKey.digit1);
    expect(bench.draft.text, 'Build the page');
    await bench.press(LogicalKeyboardKey.digit3);
    expect(bench.host.calls.last, 'open one');
    expectOne(_row('Plan it all'));
  });

  testWidgets('a stashed prompt leaves the open draft without a row', (
    tester,
  ) async {
    final bench = await showDrafts(tester);
    await tap(tester, _row('Build the page'));
    await bench.press(LogicalKeyboardKey.keyS);
    expect(bench.draft.text, isEmpty);
    expectNone(_row('Build the page'));
    expectOne(_row('Plan the release'));

    await bench.press(LogicalKeyboardKey.keyS);
    expect(bench.draft.text, 'Build the page');
    await bench.open('one');
    expectOne(_row('Build the page'));
  });

  testWidgets('a discarded draft comes back with undo unless a new one was '
      'written in its place', (tester) async {
    final bench = await showDrafts(tester);
    final row = find.ancestor(
      of: _row('Build the page'),
      matching: find.byWidgetPredicate(
        (widget) => '${widget.key}'.contains('draft-thread-'),
      ),
    );
    final discard = find.descendant(
      of: row,
      matching: find.byTooltip('Discard draft'),
    );
    await tap(tester, discard);
    expectNone(_row('Build the page'));
    expectOne(find.text('Discarded 1 draft'));
    await tap(tester, find.byKey(const Key('status undo')));
    expectOne(_row('Build the page'));

    await tap(tester, _row('Build the page'));
    await tap(tester, discard);
    expect(bench.draft.text, isEmpty);
    await bench.type('Something else');
    await tap(tester, find.byKey(const Key('status undo')));
    expect(bench.draft.text, 'Something else');
    expectOne(find.text('Failed to restore draft: The draft has new content.'));
  });
}
