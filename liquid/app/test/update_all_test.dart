import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/agent/update_all_dialog.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/sidebar_settings.dart';
import 'package:liquid/src/shortcuts/shortcut_store.dart';

import 'agent_hosts_test.dart' show FakeAgentHosts, FakeLinks, hiring;
import 'fake_backend.dart';
import 'fake_host.dart';
import 'focus_kit.dart';

const _studio = 'ws://studio.local:3774';
const _build = 'ws://build.local:3774';
const _office = 'ws://office.local:3774';
const _lab = 'ws://lab.local:3774';

ProviderUpdate _update(
  String driver, {
  String version = '1.0.0',
  String? latest = '1.1.0',
  String? instance,
  UpdateState state = .idle,
  bool canUpdate = true,
  int? at,
  String? message,
}) => ProviderUpdate(
  instance: instance ?? driver,
  driver: driver,
  name: switch (driver) {
    'claudeAgent' => 'Claude',
    'codex' => 'Codex',
    _ => driver,
  },
  version: version,
  latest: latest,
  canUpdate: canUpdate,
  state: state,
  finishedMs: at,
  message: message,
);

final _dialog = find.byType(UpdateAllDialog);
final _pill = find.byKey(const Key('provider-update'));

Finder _inDialog(String text) => inside(_dialog, find.text(text));

Finder _inPill(String text) => inside(_pill, find.text(text));

void main() {
  late FakeAgentHost mac;
  late FakeAgentHost studio;
  late FakeAgentHosts reach;
  late SessionState state;

  void tell(FakeAgentHost host, List<ProviderUpdate> updates) =>
      host.noticeNews.add(BridgeHostNotices(updates: updates));

  Future<void> press(WidgetTester tester, Finder target) async {
    await tester.tap(target);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
  }

  Iterable<String> asked(FakeAgentHost host) =>
      host.calls.where((call) => call.startsWith('update provider'));

  setUp(() {
    mac = FakeAgentHost();
    studio = FakeAgentHost()
      ..hostName = 'Studio'
      ..environment = 'studio-environment';
    reach = FakeAgentHosts()
      ..reaches[_office] = .hostOlder
      ..reaches[_lab] = .hostNewer;
  });

  Future<void> show(
    WidgetTester tester, {
    SidebarSettingsController? sidebar,
  }) async {
    await tester.binding.setSurfaceSize(const Size(1400, 1000));
    state = SessionState(mac, sidebar: sidebar);
    await state.openThread('thread-1', root: acmeRoot);
    await state.addHost(_studio, studio);
    final shortcuts = await ShortcutController.load(
      MemoryStore(.standard()),
      FakeHost(),
    );
    SavedAgentHost saved(String name, String address) => SavedAgentHost(
      name: name,
      address: address,
      client: 'liquid-mac',
      follows: hiring,
    );
    final hosts = AgentHostsController(
      settings: AgentHostsSettings([
        saved('Studio', _studio),
        saved('Build server', _build),
        saved('Office PC', _office),
        saved('Lab server', _lab),
      ]),
      bridge: reach,
      save: (_) async {},
      links: FakeLinks([]),
      workspaces: () => (all: [hiring], current: hiring),
    );
    await pumpApp(
      tester,
      AgentShell(state: state, shortcuts: shortcuts, agentHosts: hosts),
    );
  }

  testWidgets('Update all lists every change and every skipped host, and '
      'starts nothing before Update', (tester) async {
    await show(tester);
    tell(mac, [
      _update('claudeAgent', version: '2.1.9', latest: '2.2.0'),
      _update(
        'claudeAgent',
        version: '2.1.9',
        latest: '2.2.0',
        instance: 'claude-work',
      ),
      _update('pi', canUpdate: false),
    ]);
    tell(studio, [_update('codex'), _update('fx')]);
    await tester.pumpAndSettle();
    await tap(tester, _inPill('Updates for 2 agent hosts'));

    expectOne(_inDialog('Update 2 agent hosts?'));
    expectOne(_inDialog('3 provider updates'));
    expectOne(_inDialog('Claude 2.1.9 → 2.2.0'));
    expectOne(_inDialog('Codex 1.0.0 → 1.1.0'));
    expectOne(_inDialog('fx 1.0.0 → 1.1.0'));
    expectOne(_inDialog('4 skipped'));
    expectOne(_inDialog('not connected'));
    expectOne(_inDialog('its Meta-Harness is too old'));
    expectOne(_inDialog('newer than this Liquid'));
    expectOne(_inDialog('pi needs a manual update'));
    await tap(tester, _inDialog('Cancel'));
    expectNone(_dialog);
    expect(asked(mac), isEmpty);
    expect(asked(studio), isEmpty);
  });

  testWidgets('all hosts update at once, the dialog can be closed, and Retry '
      'repeats only what failed', (tester) async {
    await show(tester);
    tell(mac, [_update('claudeAgent', latest: '2.2.0')]);
    tell(studio, [_update('codex'), _update('fx')]);
    await tester.pumpAndSettle();
    final gates = [
      for (final host in [mac, studio])
        host.gates['updateProvider'] = Completer<void>(),
    ];
    await tap(tester, _pill);
    await press(tester, _inDialog('Update'));
    expect(asked(mac), ['update provider claudeAgent']);
    expect(asked(studio), ['update provider codex', 'update provider fx']);
    expectOne(_inDialog('Updating 2 agent hosts'));
    expectOne(_inDialog('0 of 2 updated. You can close this.'));

    tell(mac, [
      _update(
        'claudeAgent',
        version: '2.2.0',
        latest: '2.2.0',
        canUpdate: false,
        state: .succeeded,
        at: 5,
      ),
    ]);
    tell(studio, [
      _update(
        'codex',
        state: .queued,
        message: 'Waiting for running provider work to finish.',
      ),
      _update('fx', state: .running),
    ]);
    gates.first.complete();
    await tester.pump();
    expectOne(_inDialog('Claude 2.2.0'));
    expectOne(_inDialog('Waiting for running provider work to finish.'));
    await press(tester, _inDialog('Close'));
    expectNone(_dialog);
    expectOne(_inPill('1 of 2 updated'));

    tell(studio, [
      _update('codex', state: .failed, at: 6, message: 'No space left.'),
      _update(
        'fx',
        version: '1.1.0',
        canUpdate: false,
        state: .succeeded,
        at: 7,
      ),
    ]);
    studio.gates.remove('updateProvider');
    gates.last.complete();
    await tester.pumpAndSettle();
    await tap(tester, _inPill('Studio failed'));
    expectOne(_inDialog('1 of 2 agent hosts updated'));
    expectOne(_inDialog('No space left.'));
    expectOne(_inDialog('fx 1.1.0 · Updated'));
    studio.calls.clear();
    mac.calls.clear();
    await press(tester, _inDialog('Retry'));
    expect(asked(mac), isEmpty);
    expect(asked(studio), ['update provider codex']);
  });

  testWidgets('only what was shown runs when the list changed in the '
      'meantime', (tester) async {
    await show(tester);
    tell(mac, [_update('claudeAgent'), _update('fx')]);
    tell(studio, [_update('codex')]);
    await tester.pumpAndSettle();
    await tap(tester, _pill);
    tell(mac, [_update('claudeAgent', latest: '1.2.0'), _update('pi')]);
    await tester.pumpAndSettle();
    expectOne(_inDialog('Claude 1.0.0 → 1.1.0'));
    expectNone(inside(_dialog, find.textContaining('pi ')));

    await tap(tester, _inDialog('Update'));
    expect(asked(mac), isEmpty);
    expect(asked(studio), ['update provider codex']);
    expectOne(_inDialog('Not updated: 1.2.0 is available now'));
    expectOne(_inDialog('Nothing to update'));
    await tap(tester, _inDialog('Retry'));
    expect(asked(mac), ['update provider claudeAgent']);
  });

  testWidgets('a lost connection is no failure, and what happened is told by '
      'the host once it is back', (tester) async {
    await show(tester);
    tell(studio, [_update('codex')]);
    await tester.pumpAndSettle();
    final gate = studio.gates['updateProvider'] = Completer<void>();
    studio.failures['updateProvider'] = 'The connection was lost.';
    await tap(tester, _inPill('Updates for Studio'));
    expectOne(_inDialog('Update Studio?'));
    await press(tester, _inDialog('Update'));
    expectOne(_inDialog('Updating Studio'));

    state.failHost(_studio, 'offline');
    gate.complete();
    await tester.pumpAndSettle();
    expectOne(_inDialog('Not connected'));
    expectNone(_inDialog('Retry'));
    expectNone(inside(_dialog, find.textContaining('The connection')));

    final back = FakeAgentHost()
      ..hostName = 'Studio'
      ..environment = 'studio-environment';
    await state.addHost(_studio, back);
    tell(back, [_update('codex', state: .running)]);
    await tester.pump();
    expectOne(_inDialog('Updating Studio'));
    tell(back, [
      _update(
        'codex',
        state: .succeeded,
        version: '1.1.0',
        canUpdate: false,
        at: 9,
      ),
    ]);
    await tester.pumpAndSettle();
    expectOne(_inDialog('Studio updated'));
  });

  testWidgets('a refused update says why in the dialog, in Messages and '
      'under Providers', (tester) async {
    await show(tester);
    mac.providerStatusList = [
      BridgeProviderStatus(
        instance: 'codex',
        name: 'Codex',
        driver: 'codex',
        enabled: true,
        status: .ready,
        headline: 'Ready',
        update: _update('codex'),
      ),
    ];
    tell(mac, [_update('codex')]);
    await tester.pumpAndSettle();
    mac.failures['updateProvider'] = 'npm is missing';
    await tap(tester, _inPill('Updates for This Mac'));
    await tap(tester, _inDialog('Update'));
    expectOne(_inDialog('This Mac failed'));
    expectOne(_inDialog('npm is missing.'));
    await tap(tester, _inDialog('Close'));
    expectOne(_inPill('Codex v1.1.0 update failed'));

    await chord(tester, .metaLeft, .comma);
    await tap(tester, find.text('Providers').first);
    expectOne(find.text('Could not update Codex: npm is missing.'));
    expectOne(find.text('1 update on 1 agent host'));
    mac.failures.clear();
    await tap(tester, find.text('Update all…'));
    expectOne(_inDialog('Update This Mac?'));
  });

  testWidgets('Enter on the skipped list folds it and starts nothing', (
    tester,
  ) async {
    await show(tester);
    tell(studio, [_update('codex')]);
    await tester.pumpAndSettle();
    await tap(tester, _inPill('Updates for Studio'));
    await key(tester, .tab);
    await key(tester, .enter);
    await tester.pumpAndSettle();
    expect(asked(studio), isEmpty);
    expectNone(_inDialog('not connected').hitTestable());
  });

  testWidgets('what runs already and what is available show together, and '
      'only the available one starts', (tester) async {
    await show(tester);
    await chord(tester, .metaLeft, .comma);
    await tap(tester, find.text('Providers').first);
    tell(mac, [_update('claudeAgent'), _update('pi', state: .running)]);
    tell(studio, [_update('codex', state: .running)]);
    await tester.pump();
    await tester.pump();
    await press(tester, find.text('Update all…'));
    expectOne(_inDialog('Update This Mac?'));
    expectOne(_inDialog('1 provider update'));
    expectOne(_inDialog('Claude 1.0.0 → 1.1.0'));
    expectOne(_inDialog('pi 1.1.0 · Updating'));
    expectOne(_inDialog('Codex 1.1.0 · Updating'));
    expectOne(_inDialog(runningTurnsText));
    await press(tester, _inDialog('Update'));
    expect(asked(mac), ['update provider claudeAgent']);
    expect(asked(studio), isEmpty);
  });

  testWidgets('what did not start after an earlier success is not called '
      'updated', (tester) async {
    await show(tester);
    tell(mac, [_update('codex', state: .succeeded, at: 1)]);
    await tester.pumpAndSettle();
    await tap(tester, _inPill('Updates for This Mac'));
    tell(mac, [_update('codex', latest: '1.2.0', state: .succeeded, at: 1)]);
    await tester.pumpAndSettle();
    await tap(tester, _inDialog('Update'));
    expect(asked(mac), isEmpty);
    expectOne(_inDialog('This Mac not updated'));
    expectOne(_inDialog('Not updated: 1.2.0 is available now'));
  });

  testWidgets('one provider with two accounts starts once and is dismissed '
      'for both', (tester) async {
    await show(tester);
    ProviderUpdate work([UpdateState state = .idle]) =>
        _update('claudeAgent', instance: 'claude-work', state: state);
    tell(mac, [_update('claudeAgent'), work()]);
    await tester.pumpAndSettle();
    await tap(tester, _pill);
    tell(mac, [_update('claudeAgent'), work(.running)]);
    await tester.pump();
    expectOne(_inDialog('Updating This Mac'));
    await press(tester, _inDialog('Close'));
    expect(asked(mac), isEmpty);

    tell(mac, [_update('claudeAgent'), work()]);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Dismiss until there is a newer version'));
    tell(mac, [work()]);
    await tester.pumpAndSettle();
    expectNone(_pill);
  });

  testWidgets('an update that failed while its host was away is told in the '
      'dialog and in Messages', (tester) async {
    await show(tester);
    tell(studio, [_update('codex')]);
    await tester.pumpAndSettle();
    studio.gates['updateProvider'] = Completer<void>();
    await tap(tester, _pill);
    await press(tester, _inDialog('Update'));
    state.failHost(_studio, 'offline');
    await tester.pumpAndSettle();
    final back = FakeAgentHost()
      ..hostName = 'Studio'
      ..environment = 'studio-environment';
    await state.addHost(_studio, back);
    tell(back, [
      _update('codex', state: .failed, at: 6, message: 'No space left.'),
    ]);
    await tester.pumpAndSettle();
    expectOne(_inDialog('Studio failed'));
    await tap(tester, _inDialog('Close'));
    expectOne(_inPill('Codex v1.1.0 update failed'));
    await tap(tester, _pill);
    expectOne(_inDialog('No space left.'));
  });

  testWidgets('dismissed updates stay away until there is a newer version, '
      'also after a restart', (tester) async {
    final sidebar = SidebarSettingsController();
    await show(tester, sidebar: sidebar);
    tell(studio, [_update('codex')]);
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Dismiss until there is a newer version'));
    expectNone(_pill);

    await show(
      tester,
      sidebar: SidebarSettingsController(.fromJson(sidebar.value.toJson())),
    );
    tell(studio, [_update('codex')]);
    await tester.pumpAndSettle();
    expectNone(_pill);
    tell(studio, [_update('codex', latest: '1.2.0')]);
    await tester.pumpAndSettle();
    expectOne(_inPill('Updates for Studio'));
  });

  testWidgets('Agent hosts says which side is older and updates one host or '
      'all', (tester) async {
    reach.reaches
      ..[null] = .connected
      ..[_studio] = .connected;
    await show(tester);
    tell(mac, [_update('claudeAgent')]);
    tell(studio, [_update('codex'), _update('fx')]);
    await chord(tester, .metaLeft, .comma);
    await tap(tester, find.text('Agent hosts').first);
    expectOne(find.textContaining('Connected · 1 provider update'));
    expectOne(find.textContaining('Connected · 2 provider updates'));
    expectOne(find.textContaining('Meta-Harness is too old to connect'));
    expectOne(find.textContaining('Newer than this Liquid'));

    await tap(tester, find.bySemanticsLabel('Update Studio…'));
    expectOne(_inDialog('Update Studio?'));
    expectNone(inside(_dialog, find.textContaining('skipped')));
    await tap(tester, _inDialog('Cancel'));
    await tap(tester, find.widgetWithText(SecondaryButton, 'Update all…'));
    expectOne(_inDialog('Update 2 agent hosts?'));
  });
}
