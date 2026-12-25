import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'comment_fields_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(() => ChatMarkdown.read = (text) => plainMarkdown(text, true));

  for (final MapEntry(key: name, value: open) in commentFields.entries) {
    testWidgets('a $name is sent with ⌘⏎, and says why it cannot be sent '
        'while it is empty', (tester) async {
      final (:field, :sent, :said) = await open(tester);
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
  }
}
