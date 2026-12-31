import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets('speech follows the current step, switches, tabs and readings', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main><button className="flip" role="switch" aria-checked={!!said} onClick={() => say("yes")}>Sound</button>'
      '<button role="radio" aria-checked={!said}>Large</button>'
      '<button role="tab" aria-selected={!!said}>List</button>'
      '<button aria-current={said ? "step" : undefined}>Pay</button>'
      '<div style={{height:22}} role="slider" tabIndex={0} aria-label="Volume" aria-valuenow={2} aria-valuetext="Quiet" />'
      '<meter aria-label="Level" value={0.75} />'
      '<meter value={0.125} /><meter aria-hidden="true" value={0.875} />'
      '<table><thead><tr><th aria-sort={said ? "ascending" : "descending"}><button>Score</button></th></tr></thead></table>'
      '<div style={{height:22}} role="progressbar" aria-label="Ready" aria-valuenow={7} /></main>',
    );
    for (final on in [false, true]) {
      if (on) await app.press('flip');
      final heard = tester.semantics.simulatedAccessibilityTraversal();
      void check(String name, Matcher matcher) => expect(
        heard.where((node) => node.label == name),
        contains(matcher),
        reason: name,
      );
      check(
        'Score',
        isSemantics(hint: on ? 'Sorted ascending' : 'Sorted descending'),
      );
      check(
        'Sound',
        isSemantics(isToggled: on, isButton: false, hasTapAction: true),
      );
      check(
        'Large',
        isSemantics(isChecked: !on, isInMutuallyExclusiveGroup: true),
      );
      check('List', isSemantics(isSelected: on));
      check('Pay', isSemantics(hint: on ? 'Current step' : ''));
      check('Volume', isSemantics(value: 'Quiet', isSlider: true));
      check('Level', isSemantics(value: '0.75'));
      expect(heard.where((node) => node.value == '0.125'), hasLength(1));
      expect(heard.where((node) => node.value == '0.875'), isEmpty);
      check('Ready', isSemantics(value: '7'));
    }
  });

  testWidgets('speech keeps to what is drawn when an App contradicts itself', (
    tester,
  ) async {
    await apps.open(
      tester,
      '<main><meter aria-label="Full" value={5} aria-valuenow={90} />'
      '<div style={{height:22}} role="progressbar" aria-label="Lost" aria-valuenow="NaN" />'
      '<button role="switch" aria-checked="perhaps">Unsure</button>'
      '<button role="checkbox" aria-checked="mixed">Some</button>'
      '<input type="checkbox" aria-label="Ticked" defaultChecked={true} aria-checked="false" />'
      '<input type="date" aria-label="Day" role="slider" defaultValue="2026-12-31" aria-valuetext="Never" /></main>',
    );
    for (final (name, state) in [
      ('Full', isSemantics(value: '1')),
      ('Lost', isSemantics(value: '')),
      ('Unsure', isSemantics(isToggled: false)),
      ('Some', isSemantics(isCheckStateMixed: true, isButton: false)),
      ('Ticked', isSemantics(isChecked: true)),
      ('Day', isSemantics(value: '2026-12-31', isSlider: false)),
    ]) {
      expect(
        find.semantics.byLabel(name).evaluate().single,
        state,
        reason: name,
      );
    }
  });
}
