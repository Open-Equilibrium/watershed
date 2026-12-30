import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/while_shown.dart';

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
      threadOf('3', title: 'Read the logs', signals: signalsOf(child: true)),
    ]);
    await tester.pumpAndSettle();
    expectOne(find.text('Fix the login page'));
    expectNone(find.text('Read the logs'));
    expectOne(find.text('Write docs'));

    bench.host.announceThreads([threadOf('two', title: 'Write docs')]);
    await tester.pumpAndSettle();
    expect(find.text('Fix the login page'), findsNothing);
  });

  testWidgets('a hidden sidebar part stops listening', (tester) async {
    final changes = ValueNotifier(0);
    var builds = 0;
    await tester.pumpWidget(
      Visibility(
        visible: false,
        maintainState: true,
        child: WhileShown(
          listenable: changes,
          builder: (_) => SizedBox(width: (++builds).toDouble()),
        ),
      ),
    );
    changes.value++;
    await tester.pump();
    expect(builds, 1);
  });
}
