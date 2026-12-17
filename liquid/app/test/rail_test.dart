import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/command_center_entry.dart';
import 'package:liquid/src/agent/layout_settings.dart';
import 'package:liquid/src/agent/rail.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

class _Disk extends SettingsFile {
  _Disk() : super(File('unused'));

  final saves = <Map<String, Object?>>[];

  @override
  Future<Map<String, Object?>?> load() async => saves.lastOrNull;

  @override
  Future<void> save(Map<String, Object?> next) async => saves.add(next);
}

Future<List<String>> _tabRegions(WidgetTester tester) async {
  final regions = {
    'top row': [find.byType(CommandCenterEntry), find.byType(SidebarToggle)],
    'rail': [find.byType(Rail)],
    'sidebar': [find.byType(Sidebar)],
    'content': [find.byKey(const Key('content card'))],
  };
  final visited = <String>[];
  for (var press = 0; press < 80 && visited.lastOrNull != 'content'; press++) {
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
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

  testWidgets('a screen reader press on a rail item switches the rail', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await kit.show(tester, const [TextPart('Hello')]);
    expect(find.byKey(const Key('sidebar pull requests')), findsNothing);

    tester.semantics.tap(find.semantics.byLabel('Messages'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('sidebar pull requests')), findsOneWidget);
    semantics.dispose();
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

  testWidgets('a rail click shows a hidden sidebar and selects its section', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    await tester.tap(find.byTooltip('Hide sidebar'));
    await tester.pumpAndSettle();
    expect(find.text('Tables'), findsNothing);

    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Hide sidebar'), findsOneWidget);
    expect(find.text('Threads'), findsOneWidget);

    await tester.tap(find.byTooltip('Hide sidebar'));
    await tester.pumpAndSettle();
    await tester.tap(find.bySemanticsLabel('Library'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Hide sidebar'), findsOneWidget);
    expect(find.text('Tables'), findsOneWidget);
  });

  testWidgets('a section the rail follows to shows but is not saved', (
    tester,
  ) async {
    final disk = _Disk();
    final layout = await LayoutSettingsController.load(disk);
    await kit.show(tester, const [TextPart('Hello')], layout: layout);
    await tester.tap(find.bySemanticsLabel('Messages'));
    await tester.pumpAndSettle();
    final saves = disk.saves.length;

    final area = kit.workspace.open.value!.area;
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    kit.workspace.open.value = OpenPage(area, kit.page);
    await tester.pumpAndSettle();
    expect(
      tester.getSemantics(find.bySemanticsLabel('Library')),
      isSemantics(isSelected: true),
    );
    expect(find.text('Tables'), findsOneWidget);
    expect(disk.saves.length, saves);
    expect(disk.saves.last, {'rail': 'messages', 'sidebar': true});
  });

  testWidgets('a keyboard-focused selected rail item keeps its pool under the '
      'icon and rings the icon from outside', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    await tabTo(tester, find.byType(Rail));
    final ring = find
        .descendant(of: find.byType(Rail), matching: find.byType(FocusRing))
        .first;
    final pool = find.ancestor(of: ring, matching: find.byType(CustomPaint));
    expect(
      tester.renderObject(pool.first),
      paints
        ..circle()
        ..path(style: PaintingStyle.stroke, color: WsPalette.light.focus),
    );
  });
}
