import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('a thread that starts, changes or ends elsewhere shows in the '
      'sidebar without a reload', (tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [threadOf('one', title: 'Fix login')],
    );
    expectOne(find.text('Fix login'));

    bench.host.announceThreads([
      threadOf('one', title: 'Fix the login page'),
      threadOf('two', title: 'Write docs'),
    ]);
    await tester.pumpAndSettle();
    expectOne(find.text('Fix the login page'));
    expectOne(find.text('Write docs'));

    bench.host.announceThreads([threadOf('two', title: 'Write docs')]);
    await tester.pumpAndSettle();
    expect(find.text('Fix the login page'), findsNothing);
  });

  testWidgets('a thread another thread started stays out of the sidebar', (
    tester,
  ) async {
    await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [
        threadOf('one', title: 'Fix login'),
        threadOf(
          'two',
          title: 'Read the logs',
          signals: signalsOf(child: true),
        ),
      ],
    );
    expectOne(find.text('Fix login'));
    expect(find.text('Read the logs'), findsNothing);
  });
}
