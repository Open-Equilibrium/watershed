import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/capabilities/area_page.dart';
import 'package:liquid/src/capabilities/area_state.dart';
import 'package:liquid/src/capabilities/sets_popover.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/agents_state.dart';
import 'package:liquid/src/session/session_state.dart';

import 'capabilities_kit.dart';
import 'comments_kit.dart' show openComments;
import 'core_workspace.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';
import 'steps_kit.dart';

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
  BridgeInstructionSource shared({bool changed = false}) =>
      BridgeInstructionSource(
        origin: .everyAgent,
        name: 'Code review',
        changed: changed,
      );

  final kit = CapsKit();

  Future<void> show(WidgetTester tester, {SessionState? session}) => kit.show(
    tester,
    session: session,
    arrange: (core) => core.seedSets(),
    seams: CapabilitySeams(
      hosts: () => const ['This Mac', 'Build server'],
      threadsWith: (_) async => null,
    ),
  );

  Matcher toggled(bool on) => isSemantics(hasToggledState: true, isToggled: on);

  testWidgets('a capability opens its comments on demand', (tester) async {
    await show(tester);
    await tap(tester, inSidebar('budget-check'));
    await openComments(tester);
    expectOne(find.byKey(const Key('write comment')));
  });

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
    expectText(
      'Off: linear doesn’t start in that set’s threads, unless someone '
      'turns it on for one thread.',
    );
    expect(_focused(), 'linear in Hiring');
    expect(
      tester.getSemantics(find.bySemanticsLabel('linear in Hiring')),
      toggled(false),
    );

    await tester.sendKeyEvent(.arrowDown);
    await tester.sendKeyEvent(.arrowUp);
    await tester.sendKeyEvent(.space);
    await tester.pumpAndSettle();
    expect(kit.core.setNamed('Hiring').serverIds, [
      kit.core.idOf('linear.json'),
    ]);
    expect(
      tester.getSemantics(find.bySemanticsLabel('linear in Hiring')),
      toggled(true),
    );
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.bySemanticsLabel('linear in Hiring'));
    expect(
      FocusManager.instance.primaryFocus!.context!
          .findAncestorWidgetOfExactType<SetsButton>(),
      isNotNull,
    );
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
      final shown = inside(find.byType(AreaPage), find.text(heading));
      expect(tester.getSemantics(shown), isSemantics(isHeader: true));
    }
    expectTexts([
      'liquid-apps, liquid-tables, liquid-workspace',
      'Off: a server doesn’t start; a skill is hidden, its files and CLIs '
          'stay readable. Threads that use Hiring get a change from their next '
          'message.',
    ]);

    await tap(tester, find.bySemanticsLabel('budget-check in Hiring'));
    await tap(tester, inSidebar('budget-check'));
    expect(_bar(tester), 'In sets: Everyday');
  });

  testWidgets('the default can be dropped, a deletion names every set and a '
      'new set refuses a taken name', (tester) async {
    await show(tester);
    await tap(tester, inSidebar('Everyday'));
    await _more(tester, 'Use No set for new threads');
    expect(kit.core.tree.defaultSet, isNull);

    await tap(tester, inSidebar('budget-check'));
    await _more(tester, 'Delete skill…');
    expectOne(find.textContaining('The sets Hiring and Everyday lose it.'));
    await key(tester, .escape);

    await tap(tester, find.byTooltip('New capability set…'));
    await typeInto(tester, find.byKey(const Key('Name field')), 'hiring');
    expectOne(find.text('Another capability set has that name.'));
  });

  testWidgets('deleting a set names the agents that fall back to No set', (
    tester,
  ) async {
    final session = SessionState(null);
    await show(tester, session: session);
    session.agents.list.value = [_hiringScout(kit.core.setNamed('Hiring').id)];
    await tap(tester, inSidebar('Hiring'));
    expect(_bar(tester), 'Default for Hiring Scout');

    await _more(tester, 'Delete capability set…');
    expectTexts([
      'Delete the capability set “Hiring”?',
      'Hiring Scout and the threads that use it continue with No set.',
    ]);
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(kit.core.tree.sets.map((set) => set.name), ['Everyday']);
    expectNone(inSidebar('Hiring'));
  });

  testWidgets('a shared instruction opens only in the followed Capabilities', (
    tester,
  ) async {
    for (final followed in [false, true]) {
      await tester.pumpWidget(const SizedBox());
      final core = CoreWorkspace();
      final host = SetsHost()
        ..threadList = [threadOf('thread-1')]
        ..follows = BridgeFollows(
          workspace: followed ? core.tree.area : 'another-workspace',
          name: 'Studio',
        );
      host.session
        ..tools = toolsOf()
        ..instructionSources = [shared()];
      final state = SessionState(host);
      await state.loadStart();
      await state.openThread('thread-1', root: acmeRoot);
      await kit.show(tester, open: false, session: state, on: core);
      kit.workspace.open.value = null;
      await tester.pumpAndSettle();
      await tap(tester, find.text('Code review'));
      expect(
        find.byKey(const Key('capability header')),
        followed ? findsOneWidget : findsNothing,
      );
    }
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
