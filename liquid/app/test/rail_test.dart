import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/command_center_entry.dart';
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/theme/logo.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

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
