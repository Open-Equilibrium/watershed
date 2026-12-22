import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/icons.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'sets_kit.dart';

const _busy = 'The set can change once the current work finishes.';
const _refusal = "Tools can change once the thread's current work finishes.";
const _hiring = BridgeSetChoice(
  kind: BridgeSetChoiceKind.oneSet,
  id: 'set-hiring',
);

void main() {
  testWidgets('a new thread shows the Default set and starts with the set the '
      'person picks', (tester) async {
    final host = SetsHost();
    await showThread(tester, host, open: null);
    expectOne(inPicker('Everyday'));

    await tap(tester, picker);
    expectOne(inRow('Everyday', find.text('Default')));
    expectOne(inRow('Everyday', find.byIcon(LucideIcons.check)));
    expectOne(find.text('Applies from the next message.'));

    await tap(tester, row('Hiring'));
    expectOne(inPicker('Hiring'));
    await typeInComposer(tester, 'Screen the applicants');
    await key(tester, LogicalKeyboardKey.enter);
    expect(host.startTools, [(_hiring, noToolChanges)]);
  });

  testWidgets('a new thread follows the Default set until the person picks one '
      'or sends it', (tester) async {
    final host = SetsHost();
    Future<void> makeDefault(String? set) async {
      host
        ..hostSets = hostSetsOf(defaultSet: set)
        ..announceAgentChange();
      await tester.pumpAndSettle();
    }

    await showThread(tester, host, open: null);
    await makeDefault('set-hiring');
    expectOne(inPicker('Hiring'));
    await makeDefault(null);
    expectOne(inPicker('No set'));
    await makeDefault('set-hiring');
    await typeInComposer(tester, 'Screen the applicants');
    await key(tester, LogicalKeyboardKey.enter);
    expect(host.startTools, [(defaultSet, noToolChanges)]);

    await showThread(tester, host, open: null);
    await tap(tester, picker);
    await tap(tester, row('Everyday'));
    await makeDefault(null);
    expectOne(inPicker('Everyday'));
  });

  testWidgets('without a Default set a new thread shows No set', (
    tester,
  ) async {
    await showThread(
      tester,
      SetsHost(sets: hostSetsOf(defaultSet: null)),
      open: null,
    );
    expectOne(inPicker('No set'));
    await tap(tester, picker);
    expectOne(
      inRow('No set', find.text('Instructions and Liquid’s skills only')),
    );
    expectOne(inRow('No set', find.byIcon(LucideIcons.check)));
  });

  testWidgets("an agent's thread shows its agent's set, and a switch keeps "
      'the Chat', (tester) async {
    final host = SetsHost()..agentList = [scoutOf()];
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    expectOne(inPicker('Hiring'));
    await tap(tester, picker);
    expectOne(inRow('Hiring', find.text('Hiring Scout’s default')));

    await tap(tester, row('No set'));
    expectOne(inPicker('No set'));
    expect(host.session.calls, contains('tools noSet'));
  });

  testWidgets('a new agent starts with the picked set and takes no changes', (
    tester,
  ) async {
    final host = SetsHost();
    await showThread(tester, host, open: null);
    await tap(tester, find.byKey(const Key('new-agent')));
    await tap(tester, picker);
    expectNone(find.text('Adjust for this thread…'));
    await tap(tester, row('Hiring'));
    await typeInComposer(tester, 'Screen applicants.');
    await key(tester, LogicalKeyboardKey.enter);
    expect(host.agentChoices, [_hiring]);
  });

  testWidgets("the picker lists the sets of the thread's own host, and a "
      'draft that moves to another host forgets its pick', (tester) async {
    const night = BridgeHostSet(
      id: 'set-night',
      name: 'Night shift',
      skills: [],
      servers: [],
      tools: [],
    );
    final studio =
        SetsHost(
            sets: hostSetsOf(sets: const [night], defaultSet: 'set-night'),
            session: FakeSession(id: 'thread-9'),
          )
          ..environment = 'env-studio'
          ..threadList = [threadOf('thread-9')];
    studio.session.tools = toolsOf(set: 'set-night');
    final state = await showThread(
      tester,
      SetsHost(),
      tools: toolsOf(set: 'set-hiring'),
    );
    await state.addHost('studio', studio);
    await state.openThread('thread-9', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    expectOne(inPicker('Night shift'));
    await tap(tester, picker);
    expectNone(row('Hiring'));
    await tap(tester, row('Night shift'));

    state.newSession(start: (address: null, root: acmeRoot));
    await tester.pumpAndSettle();
    await tap(tester, picker);
    await tap(tester, row('Hiring'));
    await state.startOn('studio');
    state.chooseStartRoot('/work/studio');
    await tester.pumpAndSettle();
    expectOne(inPicker('Night shift'));
  });

  testWidgets('while the thread works the picker stays focusable and says '
      'why it is closed', (tester) async {
    final semantics = tester.ensureSemantics();
    final session = FakeSession()
      ..current = snapshotOf(turns: [runningTurn()])
      ..turnList = [runningTurn()];
    await showThread(
      tester,
      SetsHost(session: session),
      tools: toolsOf(
        set: 'set-hiring',
        changes: changesOf(servers: {'github': true}),
      ),
    );
    await tester.tap(find.byKey(const Key('composer')));
    await tabTo(tester, picker);
    expectOne(find.text(_busy));
    expect(
      tester.getSemantics(picker),
      isSemantics(
        label: 'Capability set: Hiring, 1 change',
        tooltip: _busy,
        isButton: true,
        hasEnabledState: true,
        isEnabled: false,
        isFocusable: true,
      ),
    );
    await key(tester, LogicalKeyboardKey.enter);
    expectNone(row('Everyday'));
    semantics.dispose();
  });

  testWidgets('a message waits for the set it is sent with, and stays in the '
      'composer when the set is refused', (tester) async {
    final host = SetsHost();
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    final gate = host.session.gates['setTools'] = Completer<void>();
    host.session.failures['setTools'] = _refusal;
    await tap(tester, picker);
    await tap(tester, row('Everyday'));
    expectOne(inPicker('Everyday'));
    await typeInComposer(tester, 'Go on');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    gate.complete();
    await tester.pumpAndSettle();
    expect(host.session.calls.where((call) => call.startsWith('send')), []);
    expectOne(find.text('Go on'));
    expectOne(find.textContaining(_refusal));
    expectOne(inPicker('Hiring'));
  });

  testWidgets('a set picked while another one is being refused still reaches '
      'the thread', (tester) async {
    final host = SetsHost();
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    final gate = host.session.gates['setTools'] = Completer<void>();
    host.session.failures['setTools'] = _refusal;
    await tap(tester, picker);
    await tap(tester, row('Everyday'));
    await tap(tester, picker);
    await tap(tester, row('No set'));
    gate.complete();
    await tester.pumpAndSettle();
    expect(host.session.tools!.setId, isNull);
    expectOne(inPicker('No set'));
  });

  testWidgets('a menu left open never switches the thread that replaced its '
      'own', (tester) async {
    final other = FakeSession(id: 'thread-2')..tools = toolsOf();
    final host = SetsHost()
      ..threadList = [threadOf('thread-1'), threadOf('thread-2')]
      ..sessions['thread-2'] = other;
    final state = await showThread(
      tester,
      host,
      tools: toolsOf(set: 'set-hiring'),
    );
    final left = state.thread;
    await tap(tester, picker);
    await state.openThread('thread-2', root: acmeRoot);
    await tester.pumpAndSettle();
    expectNone(row('Everyday'));

    expect(await left.tools.pick('set-everyday'), isFalse);
    await tester.pumpAndSettle();
    expect([
      ...host.session.calls,
      ...other.calls,
    ], everyElement(isNot(startsWith('tools'))));
    expectOne(find.textContaining('This thread is no longer open.'));
    expectOne(inPicker('No set'));
  });

  testWidgets('a set the host still has to hand over says so', (tester) async {
    final host = SetsHost();
    await showThread(
      tester,
      host,
      tools: toolsOf(set: 'set-hiring', pending: true),
    );
    final clock = find.descendant(
      of: picker,
      matching: find.byIcon(LucideIcons.clock),
    );
    expectOne(clock);
    await tap(tester, picker);
    expectOne(
      find.text(
        'A change to Hiring waits until the current work finishes.\n'
        'Applies from the next message.',
      ),
    );

    host.session.tools = toolsOf(set: 'set-hiring');
    host.session.emit(event(BridgeEventKind.threadChanged, 1));
    await tester.pumpAndSettle();
    expectNone(clock);
  });

  testWidgets('a change on the host reaches the open thread', (tester) async {
    final host = SetsHost();
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    host.hostSets = hostSetsOf(
      sets: const [
        BridgeHostSet(
          id: 'set-hiring',
          name: 'Recruiting',
          skills: [],
          servers: [],
          tools: [],
        ),
      ],
    );
    host.session.emit(event(BridgeEventKind.agentChanged, 0));
    await tester.pumpAndSettle();
    expectOne(inPicker('Recruiting'));
  });

  for (final (instance, driver, note) in const [
    ('claudeAgent', 'claudeAgent', null),
    ('work', 'codex', null),
    (
      'cursor',
      'cursor',
      'Cursor doesn’t get these skills; Claude Code and Codex do.',
    ),
    (
      'local',
      'opencode',
      'OpenCode doesn’t get these skills; Claude Code and Codex do. '
          'An OpenCode server set by URL gets no MCP servers either.',
    ),
    ('pi', 'pi', 'Pi gets no skills or MCP servers from a set.'),
  ]) {
    testWidgets('the menu says what $instance gets, and the sets stay '
        'choosable', (tester) async {
      final host = SetsHost()
        ..providerList = [
          BridgeProvider(
            instance: instance,
            driver: driver,
            name: switch (driver) {
              'cursor' => 'Cursor',
              'opencode' => 'OpenCode',
              'pi' => 'Pi',
              _ => 'Claude',
            },
            available: true,
            models: [modelOf('model-1', 'Model 1')],
          ),
        ];
      await showThread(tester, host, open: null);
      await tap(tester, picker);
      expectOne(
        find.text([?note, 'Applies from the next message.'].join('\n')),
      );
      await tap(tester, row('Hiring'));
      expectOne(inPicker('Hiring'));
    });
  }

  for (final (driver, note) in const [
    (
      'cursor',
      'github, mail are off here while a set limits their tools, as Agent '
          'doesn’t say which thread asks.',
    ),
    (
      'kiro',
      'github, mail may be off here while a set limits their tools, as Agent '
          'may not say which thread asks.',
    ),
    ('codex', null),
  ]) {
    testWidgets('the menu says which limited servers $driver may miss', (
      tester,
    ) async {
      BridgeToolChoice reading(String server) => BridgeToolChoice(
        server: server,
        mode: BridgeToolMode.readOnly,
        tools: const [],
      );
      final limited = BridgeHostSet(
        id: 'set-hiring',
        name: 'Hiring',
        skills: const [],
        servers: const ['github', 'mail'],
        tools: [reading('mail'), reading('github')],
      );
      final host = SetsHost(sets: hostSetsOf(sets: [limited, everyday]))
        ..providerList = [
          BridgeProvider(
            instance: driver,
            driver: driver,
            name: 'Agent',
            available: true,
            models: [modelOf('model-1', 'Model 1')],
          ),
        ];
      await showThread(tester, host, open: null);
      await tap(tester, picker);
      expect(
        find.textContaining(note ?? 'off here'),
        note == null ? findsNothing : findsOneWidget,
      );
    });
  }

  testWidgets(r'$ and / hide the skills that are off, also after a switch', (
    tester,
  ) async {
    await showThread(tester, SetsHost(), tools: toolsOf(set: 'set-hiring'));
    await typeInComposer(tester, r'$');
    expectOne(find.text('About budget-check'));
    expectNone(find.text('About standup'));

    await tap(tester, picker);
    await tap(tester, row('No set'));
    expectNone(find.text('About budget-check'));

    await typeInComposer(tester, '/');
    expectNone(find.text('Run review-pr'));
    await tap(tester, picker);
    await tap(tester, row('Everyday'));
    expectOne(find.text('Run review-pr'));
  });

  testWidgets('news of the thread keeps the open menu’s entries and its '
      'highlight', (tester) async {
    final host = SetsHost();
    await showThread(tester, host, tools: toolsOf(set: 'set-hiring'));
    await typeInComposer(tester, r'$');
    await key(tester, LogicalKeyboardKey.arrowDown);
    host.session
      ..emit(event(BridgeEventKind.threadChanged, 1))
      ..emit(event(BridgeEventKind.agentChanged, 0));
    await tester.pumpAndSettle();
    expectOne(find.text('About review-pr'));
    await key(tester, LogicalKeyboardKey.tab);
    expect(
      tester
          .widget<TextField>(find.byKey(const Key('composer')))
          .controller!
          .text,
      r'$budget-check ',
    );
  });

  testWidgets('a thread with its own tools reads Custom and follows no set', (
    tester,
  ) async {
    await showThread(
      tester,
      SetsHost(),
      tools: toolsOf(
        custom: true,
        changes: changesOf(servers: {'github': true}),
      ),
    );
    expectOne(inPicker('Custom'));
    await tap(tester, picker);
    expectOne(
      find.text(
        'This thread has its own tools and follows no set.\n'
        'Applies from the next message.',
      ),
    );
    for (final name in ['Hiring', 'Everyday', 'No set']) {
      expectNone(inRow(name, find.byIcon(LucideIcons.check)));
    }
    expectNone(find.text('Adjust for this thread…'));
  });

  testWidgets('Tide and a host without sets have no picker', (tester) async {
    final host = SetsHost(session: FakeSession()..isBuiltIn = true);
    final state = await showThread(tester, host, tools: toolsOf());
    expectNone(picker);
    state.newSession(builtIn: true);
    await tester.pumpAndSettle();
    expectNone(picker);

    host.hostSets = null;
    state.newSession();
    await tester.pumpAndSettle();
    expectNone(picker);
  });

  testWidgets('the menu opens on the current set, ↓ and ⏎ pick, esc closes, '
      'and each row tells its state', (tester) async {
    final semantics = tester.ensureSemantics();
    await showThread(tester, SetsHost(), tools: toolsOf(set: 'set-hiring'));
    await tester.tap(find.byKey(const Key('composer')));
    await tabTo(tester, picker);
    await key(tester, LogicalKeyboardKey.enter);
    expect(
      tester.getSemantics(row('Hiring')),
      isSemantics(
        label: 'Hiring',
        hasCheckedState: true,
        isChecked: true,
        isInMutuallyExclusiveGroup: true,
      ),
    );
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(row('Hiring'));

    await key(tester, LogicalKeyboardKey.enter);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    expectOne(inPicker('Everyday'));
    semantics.dispose();
  });
}
