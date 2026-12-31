import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets(
    'a screen reader started after opening hears names, states and values, '
    'also across Tab',
    semanticsEnabled: false,
    (tester) async {
      await apps.open(
        tester,
        '<main><button aria-expanded={false} aria-pressed="true">Change</button>'
        '<label>Name<input defaultValue="Ada" /></label>'
        '<input aria-label="Day" type="date" readOnly={true} defaultValue="2026-12-31" />'
        '<input aria-label="Time" type="time" disabled={true} defaultValue="13:45" />'
        '<button disabled={true}>Save</button></main>',
      );
      final handle = tester.ensureSemantics();
      for (var turn = 0; turn < 3; turn++) {
        if (turn > 0) await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pumpAndSettle();
        final form = {
          for (final node in tester.semantics.simulatedAccessibilityTraversal())
            node.label: node,
        };
        for (final (name, states) in [
          (
            'Change',
            isSemantics(
              isButton: true,
              hasExpandedState: true,
              isExpanded: false,
              isToggled: true,
              hasTapAction: true,
            ),
          ),
          ('Name', isSemantics(isTextField: true, value: 'Ada')),
          (
            'Day',
            isSemantics(
              isTextField: true,
              isReadOnly: true,
              value: '2026-12-31',
            ),
          ),
          (
            'Time',
            isSemantics(isTextField: true, isEnabled: false, value: '13:45'),
          ),
          (
            'Save',
            isSemantics(isButton: true, isEnabled: false, hasTapAction: false),
          ),
        ]) {
          expect(form[name], states, reason: name);
        }
      }
      handle.dispose();
    },
  );
}
