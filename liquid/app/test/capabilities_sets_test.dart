import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_page.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sidebar.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/session/agents_state.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';

import 'capabilities_workspace_fake.dart';
import 'fake_backend.dart';

Finder _inSidebar(String text) => find.descendant(
  of: find.byType(CapabilitiesSidebar),
  matching: find.text(text),
);

Finder _header() => find.byKey(const Key('capability header'));

String _bar(WidgetTester tester) => tester
    .widget<Text>(find.byKey(const Key('capability bar')))
    .textSpan!
    .toPlainText();

String? _focused() => FocusManager.instance.primaryFocus?.debugLabel;

Future<void> _tap(WidgetTester tester, Finder target) async {
  await tester.tap(target);
  await tester.pumpAndSettle();
}

Future<void> _more(WidgetTester tester, String label) async {
  await _tap(
    tester,
    find.descendant(of: _header(), matching: find.byTooltip('More actions')),
  );
  await _tap(tester, find.text(label).last);
}

HostAgent _hiringScout(String set) {
  final agent = agentOf('hiring-scout', title: 'Hiring Scout');
  return HostAgent(
    host: FakeAgentHost(),
    address: null,
    agent: BridgeAgent(
      id: agent.id,
      name: agent.name,
      title: agent.title,
      icon: agent.icon,
      named: agent.named,
      root: agent.root,
      model: agent.model,
      permissions: agent.permissions,
      memory: agent.memory,
      thread: agent.thread,
      threads: agent.threads,
      setId: set,
    ),
  );
}

void main() {
  final kit = CapsKit();

  Future<void> show(
    WidgetTester tester, {
    SessionState? session,
    int? threads,
  }) => kit.show(
    tester,
    session: session,
    arrange: (api) async {
      await api.seedSets();
      api.edited[api.setNamed('Hiring')] = byMara();
    },
    seams: CapabilitySeams(
      hosts: () => const ['This Mac', 'Build server'],
      threadsWith: (_) async => threads,
    ),
  );

  Matcher toggled(bool on) => isSemantics(hasToggledState: true, isToggled: on);

  testWidgets('a new MCP server is in no set until its popover puts it in '
      'one, and the set’s page follows', (tester) async {
    await show(tester);
    await _tap(tester, find.byTooltip('New MCP server…'));
    await tester.enterText(find.byKey(const Key('Name field')), 'linear');
    await tester.pumpAndSettle();
    expect(find.text('Starts off in every set.'), findsOneWidget);
    await _tap(tester, find.widgetWithText(PrimaryButton, 'Create MCP server'));
    expect(_bar(tester), 'In no set');

    await _tap(
      tester,
      find.bySemanticsLabel('Sets: choose which include linear'),
    );
    expect(
      find.bySemanticsLabel('Capability sets that include linear'),
      findsOneWidget,
    );
    expect(
      find.text(
        'Off: linear doesn’t start in that set’s threads, unless someone '
        'turns it on for one thread.',
      ),
      findsOneWidget,
    );
    expect(_focused(), 'linear in Hiring');
    expect(
      tester.getSemantics(find.bySemanticsLabel('linear in Hiring')),
      toggled(false),
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pumpAndSettle();
    expect(kit.api.calls.last, startsWith('on '));
    expect(
      tester.getSemantics(find.bySemanticsLabel('linear in Hiring')),
      toggled(true),
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('linear in Hiring'), findsNothing);
    expect(_focused(), 'Sets');
    expect(_bar(tester), 'In sets: Hiring');

    await _tap(tester, _inSidebar('Hiring'));
    expect(
      tester.getSemantics(find.bySemanticsLabel('linear in Hiring')),
      toggled(true),
    );
  });

  testWidgets('a set’s page switches its entries and says what is not a '
      'matter of the set', (tester) async {
    await show(tester);
    await _tap(tester, _inSidebar('Hiring'));
    for (final crumb in ['Capabilities', 'Capability sets', 'Hiring']) {
      expect(
        find.descendant(of: _header(), matching: find.text(crumb)),
        findsOneWidget,
      );
    }
    expect(find.text('Every agent'), findsNWidgets(3));
    expect(find.text('Always on'), findsOneWidget);
    expect(
      find.text('liquid-apps, liquid-tables, liquid-workspace'),
      findsOneWidget,
    );
    expect(
      find.text(
        'Off: a server doesn’t start; a skill is hidden, its files and CLIs '
        'stay readable. Threads that use Hiring get a change from their next '
        'message.',
      ),
      findsOneWidget,
    );

    await _tap(tester, find.bySemanticsLabel('budget-check in Hiring'));
    await _tap(tester, _inSidebar('budget-check'));
    expect(_bar(tester), 'In sets: Everyday');
  });

  testWidgets('Default moves between sets and can be dropped', (tester) async {
    await show(tester);
    expect(
      find.bySemanticsLabel('Everyday, capability set, Default'),
      findsOneWidget,
    );
    await _tap(tester, _inSidebar('Hiring'));
    expect(_bar(tester), 'No agent’s threads start with this set');
    await _tap(tester, find.text('Make default for new threads'));
    expect(_bar(tester), 'Default for new threads without an agent');
    expect(find.text('Make default for new threads'), findsNothing);
    expect(
      find.bySemanticsLabel('Hiring, capability set, Default'),
      findsOneWidget,
    );
    expect(find.bySemanticsLabel('Everyday, capability set'), findsOneWidget);

    await _more(tester, 'Use No set for new threads');
    expect(kit.api.calls.last, 'default set null');
    expect(find.bySemanticsLabel('Hiring, capability set'), findsOneWidget);
  });

  testWidgets('New capability set refuses a taken name as it is typed and '
      'opens the empty set', (tester) async {
    await show(tester);
    await _tap(tester, find.byTooltip('New capability set…'));
    final create = find.widgetWithText(PrimaryButton, 'Create set');
    await tester.enterText(find.byKey(const Key('Name field')), 'hiring');
    await tester.pumpAndSettle();
    expect(find.text('Another capability set has that name.'), findsOneWidget);
    expect(tester.widget<PrimaryButton>(create).onPressed, isNull);

    await tester.enterText(find.byKey(const Key('Name field')), 'Release');
    await tester.pumpAndSettle();
    await _tap(tester, create);
    expect(kit.api.calls.last, 'new set Release');
    expect(
      tester.getSemantics(find.bySemanticsLabel('budget-check in Release')),
      toggled(false),
    );

    await _more(tester, 'Rename…');
    await tester.enterText(find.byKey(const Key('Name field')), 'Releases');
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(PrimaryButton, 'Rename'));
    expect(_inSidebar('Releases'), findsOneWidget);
  });

  testWidgets('deleting a set names the agents that fall back to No set', (
    tester,
  ) async {
    final session = SessionState(null);
    await show(tester, session: session);
    session.agents.list.value = [_hiringScout(kit.api.setNamed('Hiring'))];
    await _tap(tester, _inSidebar('Hiring'));
    expect(_bar(tester), 'Default for Hiring Scout');

    await _more(tester, 'Delete capability set…');
    expect(find.text('Delete the capability set “Hiring”?'), findsOneWidget);
    expect(
      find.text(
        'Hiring Scout and the threads that use it continue with No set.',
      ),
      findsOneWidget,
    );
    await _tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(kit.api.calls.last, 'delete set Hiring');
    expect(_inSidebar('Hiring'), findsNothing);
  });

  for (final (threads, agent, line) in const [
    (0, false, 'No thread on a connected agent host uses it.'),
    (1, false, '1 thread continues with No set.'),
    (4, true, 'Hiring Scout and 4 threads continue with No set.'),
    (0, true, 'Hiring Scout continues with No set.'),
    (null, false, 'Threads that use it continue with No set.'),
  ]) {
    testWidgets('deleting a set says: $line', (tester) async {
      final session = SessionState(null);
      await show(tester, session: session, threads: threads);
      if (agent) {
        final hiring = kit.api.setNamed('Hiring');
        session.agents.list.value = [_hiringScout(hiring)];
      }
      await _tap(tester, _inSidebar('Hiring'));
      await _more(tester, 'Delete capability set…');
      expect(find.text(line), findsOneWidget);
    });
  }

  testWidgets('a set says who edited it last, and every page of the Area has '
      'its title at the same height', (tester) async {
    await show(tester);
    double top(String title) => tester
        .getTopLeft(
          find
              .descendant(of: find.byType(AreaPage), matching: find.text(title))
              .last,
        )
        .dy;
    await _tap(tester, _inSidebar('Hiring'));
    expect(
      tester
          .widget<Text>(find.byKey(const Key('capability meta')))
          .textSpan!
          .toPlainText(),
      'Capability set · edited 11:20 by Mara',
    );
    final hiring = top('Hiring');
    await _tap(tester, _inSidebar('calendar'));
    expect(top('calendar'), hiring);
    await _tap(tester, _inSidebar('budget-check'));
    expect(tester.getTopLeft(find.byKey(const Key('page-title'))).dy, hiring);
  });

  testWidgets('on a narrow page the bar’s action starts at the text', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Align(
          child: SizedBox(
            width: 360,
            child: AreaBar(
              leading: const Icon(LucideIcons.layers),
              line: const [('Default for ', false), ('Hiring Scout', true)],
              action: GhostButton(
                label: 'Make default for new threads',
                onPressed: () {},
              ),
            ),
          ),
        ),
      ),
    );
    final line = tester.getTopLeft(find.byKey(const Key('capability bar')));
    final action = tester.getTopLeft(find.text('Make default for new threads'));
    expect(action.dx, line.dx);
    expect(action.dy, greaterThan(line.dy));
  });

  testWidgets('deleting an entry names the sets that lose it', (tester) async {
    await show(tester);
    await _tap(tester, _inSidebar('budget-check'));
    await _more(tester, 'Delete skill…');
    expect(find.text('The sets Hiring and Everyday lose it.'), findsOneWidget);
    expect(
      find.text('It and its files leave This Mac and Build server.'),
      findsOneWidget,
    );
  });

  testWidgets('Instructions and Liquid’s own skills say they are on without '
      'a set', (tester) async {
    await show(tester);
    await _tap(tester, _inSidebar('General'));
    expect(
      _bar(tester),
      'For every agent and project on hosts that follow this Workspace.',
    );
    await _tap(tester, _inSidebar('liquid-apps'));
    expect(_bar(tester), 'Always on, in every set and with No set');
    expect(find.text('Sets'), findsNothing);
  });
}
