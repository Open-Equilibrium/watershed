import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_page.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/session/agents_state.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';

import 'capabilities_workspace_fake.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';

String _bar(WidgetTester tester) => metaOf(tester, 'bar');

String? _focused() => FocusManager.instance.primaryFocus?.debugLabel;

Future<void> _more(WidgetTester tester, String label) async {
  await tap(tester, moreActions);
  await tap(tester, find.text(label).last);
}

HostAgent _hiringScout(String set) => HostAgent(
  host: FakeAgentHost(),
  address: null,
  agent: scoutOf(set: set),
);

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
    await tap(tester, find.byTooltip('New MCP server…'));
    await typeInto(tester, find.byKey(const Key('Name field')), 'linear');
    expectOne(find.text('Starts off in every set.'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Create MCP server'));
    expect(_bar(tester), 'In no set');

    await tap(
      tester,
      find.bySemanticsLabel('Sets: choose which include linear'),
    );
    expectOne(find.bySemanticsLabel('Capability sets that include linear'));
    expectOne(
      find.text(
        'Off: linear doesn’t start in that set’s threads, unless someone '
        'turns it on for one thread.',
      ),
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
    expectNone(find.bySemanticsLabel('linear in Hiring'));
    expect(_focused(), 'Sets');
    expect(_bar(tester), 'In sets: Hiring');

    await tap(tester, inSidebar('Hiring'));
    expect(
      tester.getSemantics(find.bySemanticsLabel('linear in Hiring')),
      toggled(true),
    );
  });

  testWidgets('a set’s page switches its entries and says what is not a '
      'matter of the set', (tester) async {
    await show(tester);
    await tap(tester, inSidebar('Hiring'));
    for (final crumb in ['Capabilities', 'Capability sets', 'Hiring']) {
      expectOne(find.descendant(of: areaHeader, matching: find.text(crumb)));
    }
    expect(find.text('Every agent'), findsNWidgets(3));
    expectOne(find.text('Always on'));
    for (final heading in ['Instructions', 'Skills', 'MCP servers']) {
      final shown = find.descendant(
        of: find.byType(AreaPage),
        matching: find.text(heading),
      );
      expect(tester.getSemantics(shown), isSemantics(isHeader: true));
    }
    expectOne(find.text('liquid-apps, liquid-tables, liquid-workspace'));
    expectOne(
      find.text(
        'Off: a server doesn’t start; a skill is hidden, its files and CLIs '
        'stay readable. Threads that use Hiring get a change from their next '
        'message.',
      ),
    );

    await tap(tester, find.bySemanticsLabel('budget-check in Hiring'));
    await tap(tester, inSidebar('budget-check'));
    expect(_bar(tester), 'In sets: Everyday');
  });

  testWidgets('Default moves between sets and can be dropped', (tester) async {
    await show(tester);
    expectOne(find.bySemanticsLabel('Everyday, capability set, Default'));
    await tap(tester, inSidebar('Hiring'));
    expect(_bar(tester), 'No agent’s threads start with this set');
    await tap(tester, find.text('Make default for new threads'));
    expect(_bar(tester), 'Default for new threads without an agent');
    expectNone(find.text('Make default for new threads'));
    expectOne(find.bySemanticsLabel('Hiring, capability set, Default'));
    expectOne(find.bySemanticsLabel('Everyday, capability set'));

    await _more(tester, 'Use No set for new threads');
    expect(kit.api.calls.last, 'default set null');
    expectOne(find.bySemanticsLabel('Hiring, capability set'));
  });

  testWidgets('New capability set refuses a taken name as it is typed and '
      'opens the empty set', (tester) async {
    await show(tester);
    await tap(tester, find.byTooltip('New capability set…'));
    final create = find.widgetWithText(PrimaryButton, 'Create set');
    await typeInto(tester, find.byKey(const Key('Name field')), 'hiring');
    expectOne(find.text('Another capability set has that name.'));
    expect(tester.widget<PrimaryButton>(create).onPressed, isNull);

    await typeInto(tester, find.byKey(const Key('Name field')), 'Release');
    await tap(tester, create);
    expect(kit.api.calls.last, 'new set Release');
    expect(
      tester.getSemantics(find.bySemanticsLabel('budget-check in Release')),
      toggled(false),
    );

    await _more(tester, 'Rename…');
    await typeInto(tester, find.byKey(const Key('Name field')), 'Releases');
    await tap(tester, find.widgetWithText(PrimaryButton, 'Rename'));
    expectOne(inSidebar('Releases'));
  });

  testWidgets('deleting a set names the agents that fall back to No set', (
    tester,
  ) async {
    final session = SessionState(null);
    await show(tester, session: session);
    session.agents.list.value = [_hiringScout(kit.api.setNamed('Hiring'))];
    await tap(tester, inSidebar('Hiring'));
    expect(_bar(tester), 'Default for Hiring Scout');

    await _more(tester, 'Delete capability set…');
    expectOne(find.text('Delete the capability set “Hiring”?'));
    expectOne(
      find.text(
        'Hiring Scout and the threads that use it continue with No set.',
      ),
    );
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(kit.api.calls.last, 'delete set Hiring');
    expectNone(inSidebar('Hiring'));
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
      await tap(tester, inSidebar('Hiring'));
      await _more(tester, 'Delete capability set…');
      expectOne(find.text(line));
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
    await tap(tester, inSidebar('Hiring'));
    expect(metaOf(tester), 'Capability set · edited 11:20 by Mara');
    final hiring = top('Hiring');
    await tap(tester, inSidebar('calendar'));
    expect(top('calendar'), hiring);
    await tap(tester, inSidebar('budget-check'));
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
    await tap(tester, inSidebar('budget-check'));
    await _more(tester, 'Delete skill…');
    expectOne(find.text('The sets Hiring and Everyday lose it.'));
    expectOne(find.text('It and its files leave This Mac and Build server.'));
  });

  testWidgets('Instructions and Liquid’s own skills say they are on without '
      'a set', (tester) async {
    await show(tester);
    await tap(tester, inSidebar('General'));
    expect(
      _bar(tester),
      'For every agent and project on hosts that follow this Workspace.',
    );
    await tap(tester, inSidebar('liquid-apps'));
    expect(_bar(tester), 'Always on, in every set and with No set');
    expectNone(find.text('Sets'));
  });
}
