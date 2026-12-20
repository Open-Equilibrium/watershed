import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/provider_mark.dart';
import 'package:liquid/src/theme/theme.dart';

void main() {
  Future<void> mark(WidgetTester tester, String instance, String name) =>
      tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Center(
            child: ProviderMark(instance: instance, name: name),
          ),
        ),
      );

  testWidgets('a provider whose vendor allows its logo shows the logo', (
    tester,
  ) async {
    for (final (instance, name) in [
      ('codex', 'Codex'),
      ('cursor', 'Grok Build'),
      ('opencode', 'OpenCode'),
      ('pi', 'Pi'),
    ]) {
      await mark(tester, instance, name);
      expect(find.bySemanticsLabel(name), findsOneWidget);
      expect(find.text(providerInitials(name)), findsNothing, reason: name);
    }
  });

  testWidgets('a provider without a usable logo keeps its initials', (
    tester,
  ) async {
    for (final (instance, name) in [
      ('claudeAgent', 'Claude'),
      ('antigravity', 'Antigravity'),
      ('muse', 'Muse Code'),
      ('grok', 'Grok'),
    ]) {
      await mark(tester, instance, name);
      expect(find.text(providerInitials(name)), findsOneWidget, reason: name);
    }
  });
}
