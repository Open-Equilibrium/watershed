import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/command_center_entry.dart';
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/logo.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Future<List<String>> _tabRegions(WidgetTester tester) async {
  final regions = {
    'top row': [find.byType(CommandCenterEntry), find.byType(SidebarToggle)],
    'rail': [find.byType(Rail)],
    'sidebar': [find.byType(Sidebar)],
    'content': [find.byKey(const Key('content card'))],
  };
  final visited = <String>[];
  for (var press = 0; press < 80 && visited.lastOrNull != 'content'; press++) {
    await tester.sendKeyEvent(.tab);
    await tester.pumpAndSettle();
    final focus = FocusManager.instance.primaryFocus?.context;
    final region = regions.entries
        .where(
          (entry) => entry.value.any(
            (finder) => find
                .descendant(of: finder, matching: find.byType(Focus))
                .evaluate()
                .contains(focus),
          ),
        )
        .map((entry) => entry.key)
        .firstOrNull;
    if (region != null && visited.lastOrNull != region) visited.add(region);
  }
  return visited;
}

void main() {
  final kit = CoreKit(statusBar: true);

  testWidgets(
    'the logo stands beside the search field, below the window buttons on '
    'macOS, and the rail follows it at one distance',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      final logo = find.descendant(
        of: find.byType(Rail),
        matching: find.byType(LiquidMark),
      );
      final search = tester.getCenter(find.byType(CommandCenterEntry)).dy;
      for (final _ in ['shown', 'hidden']) {
        final mark = tester.getRect(logo);
        defaultTargetPlatform == .macOS
            ? expect(mark.top, 50)
            : expect(mark.center.dy, search);
        final library = tester.getRect(find.bySemanticsLabel('Library'));
        expect(library.top - mark.bottom, 16);
        await tester.tap(find.byType(SidebarToggle));
        await tester.pumpAndSettle();
      }
    },
    variant: const TargetPlatformVariant({.linux, .macOS}),
  );

  testWidgets('Library lists the Workspace with Automations and History, and '
      'Messages lists agents and threads with Usage and Workflows', (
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
    expect(find.byKey(const Key('sidebar usage')), findsOneWidget);
    expect(find.byKey(const Key('sidebar workflows')), findsOneWidget);
    expect(find.text('Tables'), findsNothing);
    expect(find.byKey(const Key('sidebar history')), findsNothing);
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

  testWidgets(
    'Tab visits the top row, the rail, the sidebar, then the content',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      expect(await _tabRegions(tester), [
        'top row',
        'rail',
        'sidebar',
        'content',
      ]);
    },
  );

  testWidgets('hiding the sidebar is saved in the layout', (tester) async {
    final layout = LayoutSettingsController();
    await kit.show(tester, const [TextPart('Hello')], layout: layout);
    await tap(tester, find.byTooltip('Hide sidebar'));
    expect(layout.value.sidebar, isFalse);

    await tap(tester, find.bySemanticsLabel('Messages'));
    expectOne(find.byTooltip('Hide sidebar'));
    expect(
      tester.getSemantics(find.bySemanticsLabel('Messages')),
      isSemantics(isSelected: true),
    );
    final area = kit.workspace.open.value!.area;
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    kit.workspace.open.value = OpenPage(area, kit.page);
    await tester.pumpAndSettle();
    expect(layout.value.rail, RailItem.messages);
    tester.semantics.tap(find.semantics.byLabel('Library'));
    await tester.pumpAndSettle();
    expect(layout.value.rail, RailItem.library);
  });
}
