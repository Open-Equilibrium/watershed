import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_kit.dart';

void main() {
  testWidgets(
    'a screen reader started after opening hears the form across Tab',
    semanticsEnabled: false,
    (tester) async {
      final kit = CssKit(tester);
      await kit.show(
        el('main', 0, 1, [
          el('button', 1, 0, ['Change'], {'aria-expanded': 'false'}),
          el('label', 2, 0, [
            'Name',
            el('input', 3, 0, [], {'value': 'Ada'}),
          ]),
          el('input', 4, 0, [], {
            'aria-label': 'Day',
            'type': 'date',
            'value': '2026-12-31',
          }),
          el('input', 5, 0, [], {
            'aria-label': 'Departure',
            'type': 'time',
            'value': '13:45',
          }),
          el('button', 6, 0, ['Save'], {'disabled': true}),
        ]),
        const [
          {'display': 'block', 'font-size': 12, 'height': 40, 'width': 170},
          {'display': 'block'},
        ],
      );
      final handle = tester.ensureSemantics();
      for (var i = 0; i < 3; i++) {
        if (i > 0) await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pumpAndSettle();
        final form = {
          for (final node in tester.semantics.simulatedAccessibilityTraversal())
            if (node.label.isNotEmpty) node.label: node,
        };
        expect(form['Change']?.flagsCollection.isButton, isTrue);
        expect(
          form['Change'],
          isSemantics(
            hasExpandedState: true,
            isExpanded: false,
            hasTapAction: true,
          ),
        );
        expect(
          form['Save'],
          isSemantics(
            isButton: true,
            hasEnabledState: true,
            isEnabled: false,
            hasTapAction: false,
          ),
        );
        for (final (label, value) in [
          ('Name', 'Ada'),
          ('Day', '2026-12-31'),
          ('Departure', '13:45'),
        ]) {
          expect(form[label]?.value, value, reason: label);
          expect(
            form[label]?.flagsCollection.isTextField,
            isTrue,
            reason: label,
          );
        }
      }
      handle.dispose();
    },
  );
}
