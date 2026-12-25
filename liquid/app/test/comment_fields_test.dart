import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/comment_field.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'comment_fields_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(() => ChatMarkdown.read = (text) => plainMarkdown(text, true));

  for (final MapEntry(key: name, value: open) in commentFields.entries) {
    testWidgets('a $name is sent with ⌘⏎, and says why it cannot be sent '
        'while it is empty', (tester) async {
      final (:field, :sent, :said, refused: _) = await open(tester);
      final dimmed = find.byTooltip('Write something first');
      await typeInto(tester, field, ' ');
      final waiting = dimmed.evaluate().length;
      expect(waiting, isPositive);
      await chord(tester, .metaLeft, .enter);
      expect(sent(), isNot(contains(startsWith(said('')))));

      await typeInto(tester, field, 'Looks good');
      expect(dimmed, findsNWidgets(waiting - 1));
      await chord(tester, .metaLeft, .enter);
      expect(sent(), contains(said('Looks good')));
    });

    if (name == 'comment on a line') continue;
    testWidgets('a $name that is refused stays written', (tester) async {
      final (:field, :sent, :said, :refused) = await open(tester);
      final text = refused!();
      await typeInto(tester, field, text);
      await chord(tester, .metaLeft, .enter);
      expect(sent(), isNot(contains(said(text.trim()))));
      expect(textIn(tester, field).controller.text, text);
    });
  }

  testWidgets('a refused comment waits for its field to be shown again, and '
      'esc gives it up', (tester) async {
    final drafts = <String, String>{};
    final asked = <String>[];
    var left = 0;
    Future<void> show() => pumpApp(
      tester,
      Scaffold(
        body: CommentField(
          draft: (drafts, 'page'),
          hint: 'Comment',
          send: 'Send',
          onSend: (text) {
            asked.add(text);
            return false;
          },
          onCancel: () => left++,
        ),
      ),
    );
    await show();
    await typeInto(tester, find.byType(TextField), 'Looks good');
    await chord(tester, .controlLeft, .enter);
    expect(asked, ['Looks good']);
    await tester.pumpWidget(const SizedBox.shrink());
    await show();
    expectOne(find.text('Looks good'));

    await tap(tester, find.byType(TextField));
    await key(tester, .escape);
    expect(left, 1);
    expect(drafts, isEmpty);
  });

  testWidgets('a comment is sent once, and a locked field waits for it', (
    tester,
  ) async {
    final asked = <String>[];
    final sending = Completer<bool>();
    await pumpApp(
      tester,
      Scaffold(
        body: CommentField(
          hint: 'Comment',
          send: 'Send',
          lockedWhileSending: true,
          onSend: (text) {
            asked.add(text);
            return sending.future;
          },
        ),
      ),
    );
    final field = find.byType(TextField);
    await typeInto(tester, field, 'Looks good');
    for (var twice = 0; twice < 2; twice++) {
      await chord(tester, .metaLeft, .enter);
    }
    expect(asked, ['Looks good']);
    expect(tester.widget<TextField>(field).readOnly, isTrue);
    sending.complete(true);
    await tester.pumpAndSettle();
    expect(textIn(tester, field).controller.text, isEmpty);
    expect(tester.widget<TextField>(field).readOnly, isFalse);
  });
}
