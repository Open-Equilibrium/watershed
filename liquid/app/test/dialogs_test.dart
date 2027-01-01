import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/confirm.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/dialog_form.dart';
import 'package:liquid/src/waits.dart';

import 'focus_kit.dart';

final _field = find.byKey(const Key('Name field'));

class const _Waiting({
  required final Future<void> Function() work,
  required final List<String> said,
}) extends StatefulWidget {
  @override
  State<_Waiting> createState() => _WaitingState();
}

class _WaitingState() extends State<_Waiting> with Waits<_Waiting> {
  @override
  Widget build(BuildContext context) => Column(
    children: [
      TextButton(
        onPressed: () async {
          final done = await waitFor(
            widget.work,
            failed: (error) => 'Not saved: $error',
          );
          widget.said.add('$done');
        },
        child: Text(waiting ? 'Saving…' : 'Save'),
      ),
      if (problem case final problem?) Text(problem),
    ],
  );
}

void main() {
  testWidgets('faint dialog text stays readable over contrasting content', (
    tester,
  ) async {
    for (final mode in Brightness.values) {
      final theme = liquidTheme(mode);
      final ws = theme.extension<WsTheme>()!.palette;
      final key = GlobalKey();
      await tester.pumpWidget(
        MaterialApp(
          theme: theme,
          home: RepaintBoundary(
            key: key,
            child: ColoredBox(
              color: mode == .light ? Colors.black : Colors.white,
              child: SettingsDialog(
                onClose: () {},
                child: const SizedBox.expand(),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(key),
      );
      final background = await tester.runAsync(() async {
        final image = await boundary.toImage();
        final bytes = (await image.toByteData())!;
        final at = (image.width * (image.height ~/ 2) + image.width ~/ 2) * 4;
        image.dispose();
        return Color.fromARGB(
          255,
          bytes.getUint8(at),
          bytes.getUint8(at + 1),
          bytes.getUint8(at + 2),
        );
      });
      final a = ws.textFaint.computeLuminance() + 0.05;
      final b = background!.computeLuminance() + 0.05;
      expect(a > b ? a / b : b / a, greaterThanOrEqualTo(4.5));
    }
  });

  final answers = <Object?>[];
  setUp(answers.clear);

  Future<void> ask(
    WidgetTester tester,
    Future<Object?> Function(BuildContext context) question,
  ) async {
    await pumpApp(
      tester,
      Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () async => answers.add(await question(context)),
            child: const Text('Ask'),
          ),
        ),
      ),
    );
    await tap(tester, find.text('Ask'));
  }

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(_field, text);
    await tester.pump();
  }

  testWidgets('permanent deletion starts on Cancel and Tab reaches Delete', (
    tester,
  ) async {
    await ask(
      tester,
      (context) => confirmDanger(
        context,
        title: 'Delete it?',
        action: 'Delete',
        cancelFirst: true,
      ),
    );
    await key(tester, .enter);
    expect(answers, [false]);
    await tap(tester, find.text('Ask'));
    await key(tester, .tab);
    await key(tester, .enter);
    expect(answers, [false, true]);
  });

  testWidgets('a refused question says why and cannot be agreed to', (
    tester,
  ) async {
    await ask(
      tester,
      (context) => confirmAction(
        context,
        title: 'Move it?',
        action: 'Move',
        refused: 'It is in use',
      ),
    );
    expect(
      tester.widget<PrimaryButton>(find.byType(PrimaryButton)).disabledReason,
      'It is in use',
    );
    await tap(tester, find.text('Move'));
    await key(tester, .enter);
    expect(answers, isEmpty);
  });

  testWidgets('one thing is waited for at a time, and its failure stands '
      'until the next try', (tester) async {
    var calls = 0;
    var gate = Completer<void>();
    await pumpApp(
      tester,
      Scaffold(
        body: _Waiting(
          said: answers.cast(),
          work: () {
            calls++;
            return gate.future;
          },
        ),
      ),
    );
    await tap(tester, find.text('Save'));
    await tap(tester, find.text('Saving…'));
    expect(calls, 1);
    expect(answers, ['false']);
    gate.completeError('offline');
    await tester.pumpAndSettle();
    expectOne(find.text('Not saved: offline'));
    gate = Completer();
    await tap(tester, find.text('Save'));
    expectNone(find.text('Not saved: offline'));
    gate.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Save'));
    expect(answers, ['false', 'false', 'true']);
  });

  testWidgets('a form waits for its answer and stays open when it is refused', (
    tester,
  ) async {
    final gates = <Completer<String>>[];
    final name = TextEditingController();
    await ask(
      tester,
      (context) => askForm<String>(
        context,
        FormDialog(
          title: 'Invite',
          action: 'Send',
          doing: 'Sending…',
          wait: 'Wait until it is sent',
          fields: [name],
          send: () => (gates..add(Completer())).last.future,
          failed: (error) => 'Not sent: $error',
          children: (_, _) => [DialogField(label: 'Name', controller: name)],
        ),
      ),
    );
    String? why() =>
        tester.widget<PrimaryButton>(find.byType(PrimaryButton)).disabledReason;
    await type(tester, 'Ada');
    await tap(tester, find.text('Send'));
    expectOne(find.text('Sending…'));
    expect(why(), 'Wait until it is sent');
    await key(tester, .escape);
    gates.last.completeError('offline');
    await tester.pumpAndSettle();
    expectOne(find.text('Not sent: offline'));
    await tap(tester, find.text('Send'));
    gates.last.complete('sent to Ada');
    await tester.pumpAndSettle();
    expectNone(find.text('Invite'));
    expect(answers, ['sent to Ada']);
  });
}
