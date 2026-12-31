import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  testWidgets('naming a new area leaves the others as they are', (
    tester,
  ) async {
    await kit.show(tester, const []);
    final first = kit.core.areas.single.name;
    await tap(tester, find.byTooltip('Settings'));
    final settings = find.byKey(const Key('settings'));
    await tap(tester, inside(settings, find.text('General')));
    await tap(tester, find.byKey(const Key('new area')));
    await tester.enterText(find.byKey(const Key('Name field')), 'Work');
    await tester.pump();
    await key(tester, .enter);
    expect([for (final area in kit.core.areas) area.name], [first, 'Work']);
  });
}
