import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/held.dart';

import 'focus_kit.dart';

class const _Names({
  super.key,
  required final Future<List<String>> Function() read,
}) extends StatefulWidget {
  @override
  State<_Names> createState() => _NamesState();
}

class _NamesState() extends State<_Names> with Holds {
  late final names = hold('names', () => widget.read());

  @override
  Widget build(BuildContext context) => Column(
    children: names.rows((names) => [Text('Names: ${names.join(', ')}')]),
  );
}

Future<void> settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump();
}

void main() {
  final shown = GlobalKey<_NamesState>();
  late List<Completer<List<String>>> reads;
  setUp(() => reads = []);

  Held<List<String>> held() => shown.currentState!.names;

  Future<void> show(WidgetTester tester) => pumpApp(
    tester,
    Scaffold(
      body: _Names(
        key: shown,
        read: () => (reads..add(Completer())).last.future,
      ),
    ),
  );

  testWidgets('only the newest read counts, and what it had stays shown', (
    tester,
  ) async {
    await show(tester);
    unawaited(held().read());
    reads[1].complete(['new']);
    reads[0].complete(['old']);
    await settle(tester);
    expectOne(find.text('Names: new'));
    unawaited(held().read());
    reads.last.completeError('offline');
    await settle(tester);
    expectOne(find.text('Names: new'));
    expectOne(find.text('Could not read the names: offline'));
  });

  testWidgets('a change shows at once and an older read does not undo it', (
    tester,
  ) async {
    await show(tester);
    reads.last.complete(['Ada']);
    await settle(tester);
    unawaited(held().read());
    final sent = Completer<void>();
    unawaited(held().change(['Bo'], () => sent.future));
    reads.last.complete(['Ada']);
    await settle(tester);
    expectOne(find.text('Names: Bo'));
    sent.completeError('full');
    await settle(tester);
    expectOne(find.text('Could not save the names: full'));
    reads.last.complete(['Ada']);
    await settle(tester);
    expectOne(find.text('Names: Ada'));
    expectOne(find.text('Could not save the names: full'));
  });
}
