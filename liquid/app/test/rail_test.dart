import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/settings_page.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

class _Disk extends SettingsFile {
  _Disk() : super(File('unused'));

  Map<String, Object?>? json;

  @override
  Future<Map<String, Object?>?> load() async => json;

  @override
  Future<void> save(Map<String, Object?> next) async => json = next;
}

void main() {
  final kit = PageKit(statusBar: true);

  testWidgets('the rail names Library and Messages, marks the shown one and '
      'opens Settings from its gear', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    expect(tester.getSize(find.byType(Rail)).width, railWidth);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Library')),
      isSemantics(isButton: true, isSelected: true),
    );
    expect(
      tester.getSemantics(find.bySemanticsLabel('Messages')),
      isSemantics(isButton: true, isSelected: false),
    );

    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
    expect(
      tester.getSemantics(find.bySemanticsLabel('Messages')),
      isSemantics(isSelected: true),
    );

    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    expect(find.byType(SettingsPage), findsOneWidget);
  });

  testWidgets('Library lists the Workspace with Automations and History, and '
      'Messages lists agents and threads with the Git rows and Usage', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    expect(find.text('Tables'), findsOneWidget);
    expect(find.byKey(const Key('sidebar automations')), findsOneWidget);
    expect(find.byKey(const Key('sidebar history')), findsOneWidget);
    expect(find.text('Threads'), findsNothing);
    expect(find.byKey(const Key('sidebar usage')), findsNothing);

    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
    expect(find.text('Agents'), findsOneWidget);
    expect(find.text('Threads'), findsOneWidget);
    expect(find.byKey(const Key('sidebar pull requests')), findsOneWidget);
    expect(find.byKey(const Key('sidebar issues')), findsOneWidget);
    expect(find.byKey(const Key('sidebar usage')), findsOneWidget);
    expect(find.text('Tables'), findsNothing);
    expect(find.byKey(const Key('sidebar history')), findsNothing);
  });

  testWidgets('the rail choice and a hidden sidebar are restored on the next '
      'start', (tester) async {
    final disk = _Disk();
    final before = await LayoutSettingsController.load(disk);
    await kit.show(tester, const [TextPart('Hello')], layout: before);
    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Hide sidebar'));
    await tester.pumpAndSettle();

    await tester.pumpWidget(const SizedBox.shrink());
    final after = await LayoutSettingsController.load(disk);
    await kit.show(tester, const [TextPart('Hello')], layout: after);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Messages')),
      isSemantics(isSelected: true),
    );
    expect(find.byTooltip('Show sidebar'), findsOneWidget);
  });

  testWidgets('without a Workspace the rail shows Messages alone', (
    tester,
  ) async {
    final state = SessionState(FakeAgentHost());
    await state.loadStart();
    await pumpApp(tester, AgentShell(state: state));
    expect(find.bySemanticsLabel('Library'), findsNothing);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Messages')),
      isSemantics(isSelected: true),
    );
    expect(find.text('Threads'), findsOneWidget);
  });
}
