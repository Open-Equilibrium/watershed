import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/secret_box.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/settings/limit_sources_section.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  late FakeAgentHost host;

  Future<void> show(
    WidgetTester tester, {
    List<BridgeSavedLimitSource> saved = const [],
  }) {
    host = FakeAgentHost()..savedLimitSources.addAll(saved);
    return pumpApp(
      tester,
      Scaffold(body: LimitSourcesSection(host: host)),
      size: const Size(1250, 900),
    );
  }

  List<String> changes() => [
    for (final call in host.calls)
      if (call.startsWith('add source') || call.startsWith('remove source'))
        call,
  ];

  Finder field(String label) => find.descendant(
    of: find.byWidgetPredicate(
      (widget) => widget is SecretBox && widget.label == label,
    ),
    matching: find.byType(EditableText),
  );
  Finder button(String label) =>
      inside(find.byType(ActionDialog), find.text(label));

  testWidgets('a hub is added with its key, which is never shown', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.text('Add hub'));
    final add = find.widgetWithText(PrimaryButton, 'Add hub');
    expect(tester.widget<PrimaryButton>(add).onPressed, isNull);
    await tester.enterText(field('Hub URL'), 'https://hub.example.com');
    await tester.pumpAndSettle();
    expect(
      tester.widget<PrimaryButton>(add).disabledReason,
      'Enter the management key first',
    );
    await tester.enterText(field('Management key'), 'test-key');
    await tester.pumpAndSettle();
    expect(
      tester.widget<EditableText>(field('Management key')).obscureText,
      isTrue,
    );
    await tap(tester, button('Add hub'));
    expect(changes(), [
      'add source cliProxy null https://hub.example.com test-key',
    ]);
    expectNone(find.byType(ActionDialog));
    expectOne(find.text('https://hub.example.com'));
    expectNone(find.textContaining('test-key'));
  });

  testWidgets('a source that T3 refuses stays in the dialog with the reason', (
    tester,
  ) async {
    await show(tester);
    host.failures['addLimitSource'] = StateError('the address is not usable');
    await tap(tester, find.text('Add HTTP source'));
    await tester.enterText(field('Endpoint URL'), 'https://quota.example.com');
    await tester.enterText(field('Label (optional)'), 'Quota page');
    await tester.pumpAndSettle();
    await tap(tester, button('Add source'));
    expectOne(find.textContaining('the address is not usable'));
    expect(changes(), [
      'add source http Quota page https://quota.example.com ',
    ]);
    host.failures.clear();
    await tap(tester, button('Add source'));
    expectNone(find.byType(ActionDialog));
    expectOne(find.text('Quota page'));
    expectOne(find.text('HTTP quota source · https://quota.example.com'));
  });

  testWidgets('a source is removed only after a confirmation', (tester) async {
    await show(
      tester,
      saved: const [
        BridgeSavedLimitSource(
          id: 'team',
          kind: BridgeLimitSourceKind.cliProxy,
          label: 'Team hub',
          url: 'https://hub.example.com',
          enabled: false,
        ),
      ],
    );
    expectOne(find.text('CLI Proxy · Disabled · https://hub.example.com'));
    await tap(tester, find.text('Remove'));
    expectOne(find.text('Remove Team hub?'));
    await tap(tester, find.text('Cancel'));
    expect(changes(), isEmpty);
    await tap(tester, find.text('Remove'));
    await tap(tester, find.widgetWithText(DangerButton, 'Remove'));
    expect(changes(), ['remove source team']);
    expectNone(find.text('Team hub'));
  });
}
