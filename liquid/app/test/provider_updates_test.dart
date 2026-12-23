import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/provider_update_pill.dart';
import 'package:liquid/src/agent/update_all_dialog.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/host_notices.dart';
import 'package:liquid/src/settings/providers_pane.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeProviderUpdate _update(
  BridgeUpdateState state, {
  String driver = 'codex',
  String? instance,
  String name = 'Codex',
  int? at,
  String? message,
}) => BridgeProviderUpdate(
  instance: instance ?? driver,
  driver: driver,
  name: name,
  version: '1.3.0',
  latest: '1.4.0',
  canUpdate: state != .succeeded,
  state: state,
  finishedMs: at,
  message: message,
);

BridgeProviderStatus _status(BridgeProviderUpdate update) =>
    BridgeProviderStatus(
      instance: update.instance,
      name: update.name,
      driver: 'codex',
      enabled: true,
      status: .ready,
      headline: 'Ready',
      version: update.version,
      update: update,
    );

const _idle = BridgeUpdateState.idle;
const _running = BridgeUpdateState.running;
const _done = BridgeUpdateState.succeeded;
const _failed = BridgeUpdateState.failed;

String _name(String? address) => address ?? 'This Mac';

final _pill = find.byKey(const Key('provider-update'));

void main() {
  Future<void> tell(
    WidgetTester tester,
    FakeAgentHost host,
    List<BridgeProviderUpdate> updates,
  ) async {
    host.noticeNews.add(BridgeHostNotices(updates: updates));
    await tester.pump();
  }

  Future<FakeAgentHost> showSidebar(WidgetTester tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
    );
    return bench.host;
  }

  testWidgets('an update shows once it is available and while it runs, and '
      'leaves soon after it succeeded', (tester) async {
    final host = await showSidebar(tester);
    await tell(tester, host, [_update(_idle)]);
    expectOne(inside(_pill, find.text('Updates for This Mac')));
    await tell(tester, host, [_update(_running)]);
    expectOne(inside(_pill, find.text('Updating Codex')));
    await tell(tester, host, [_update(_done, at: 5)]);
    expectOne(inside(_pill, find.text('Codex updated: v1.3.0')));
    await tester.pump(updateSuccessShown);
    expectNone(_pill);
  });

  testWidgets('a failed update stays until it is dismissed, and what ended '
      'before the host was connected is only an available update', (
    tester,
  ) async {
    final host = await showSidebar(tester);
    await tell(tester, host, [_update(_failed, at: 1)]);
    expectOne(inside(_pill, find.text('Updates for This Mac')));
    await tell(tester, host, [_update(_failed, at: 2)]);
    expectOne(inside(_pill, find.text('Codex v1.4.0 update failed')));
    await tap(tester, find.byTooltip('Dismiss until provider status changes'));
    expectNone(_pill);
    await tell(tester, host, [_update(_failed, at: 3)]);
    expectOne(_pill);

    await tap(tester, inside(_pill, find.textContaining('update failed')));
    expectOne(inside(find.byType(UpdateAllDialog), find.text('Retry')));
  });

  testWidgets('an update that failed while the sidebar was hidden is told when '
      'it opens, and stays through hiding it again', (tester) async {
    final host = await showSidebar(tester);
    await tell(tester, host, [_update(_running)]);
    Future<void> toggle() =>
        tap(tester, find.byTooltip(RegExp('(Hide|Show) sidebar')));
    await toggle();
    expectNone(_pill);
    await tell(tester, host, [_update(_failed, at: 2)]);
    for (var times = 0; times < 2; times++) {
      await toggle();
      expectOne(inside(_pill, find.text('Codex v1.4.0 update failed')));
      await toggle();
    }
    await toggle();
    await tap(tester, find.byTooltip('Dismiss until provider status changes'));
    await toggle();
    await toggle();
    expectNone(_pill);
  });

  test('updates of several providers are told together, a provider once', () {
    final running = updateNotice(
      {
        null: [
          _update(_running, instance: 'codex-work'),
          _update(_running),
          _update(_running, driver: 'claudeAgent', name: 'Claude'),
          _update(_failed, driver: 'pi', name: 'Pi', at: 9),
        ],
      },
      const {},
      nameOf: _name,
    );
    expect(running!.title, 'Updating 2 providers');
    expect(running.description, 'Codex and Claude updates are in progress.');

    final hosts = {
      null: [_update(_done, at: 1)],
      'box': [
        _update(_failed, driver: 'pi', name: 'Pi', at: 9, message: 'No npm.'),
        _update(.unchanged, driver: 'fx', name: 'fx', at: 4),
      ],
    };
    final failed = updateNotice(hosts, const {}, nameOf: _name);
    expect(failed!.tone, UpdateTone.error);
    expect(failed.description, 'No npm.');
    expect(failed.title, 'box failed');
    expect(
      updateNotice(hosts, failed.keys, nameOf: _name)!.tone,
      UpdateTone.available,
    );

    final one = {'box': hosts['box']!};
    final newest = updateNotice(one, const {}, nameOf: _name);
    expect(newest!.title, 'Pi v1.4.0 update failed');
    final next = updateNotice(one, newest.keys, nameOf: _name);
    expect(next!.title, 'fx still needs an update');
    expect(
      next.description,
      'fx still appears outdated. Review provider settings for details.',
    );
  });

  group('the providers page', () {
    late FakeAgentHost host;
    late HostNotices notices;

    Future<void> show(WidgetTester tester, BridgeProviderUpdate update) {
      host = FakeAgentHost()..providerStatusList = [_status(update)];
      notices = HostNotices()..put(null, BridgeHostNotices(updates: [update]));
      return pumpApp(
        tester,
        Scaffold(
          body: ProvidersPane(host: host, notices: notices),
        ),
        size: const Size(1250, 1800),
      );
    }

    void tellNow(BridgeProviderUpdate update) {
      host.providerStatusList = [_status(update)];
      notices.put(null, BridgeHostNotices(updates: [update]));
    }

    testWidgets('updates a provider on request and tells what went wrong', (
      tester,
    ) async {
      await show(tester, _update(_idle));
      expectOne(find.text('Update available: install v1.4.0.'));
      final gate = host.gates['updateProvider'] = Completer<void>();
      await tester.tap(find.text('Update now'));
      await tester.pump();
      expectOne(find.text('Updating'));
      expectNone(find.text('Update now'));
      host.providerStatusList = [
        _status(_update(_failed, message: 'The command timed out.')),
      ];
      gate.complete();
      await tester.pumpAndSettle();
      expect(host.calls, contains('update provider codex'));
      expectOne(find.text('The command timed out.'));

      host.failures['updateProvider'] = 'offline';
      await tap(tester, find.text('Update now'));
      expectOne(find.text('Could not update Codex: offline.'));
    });

    testWidgets('forgets a lost answer once the host tells how the update '
        'went on', (tester) async {
      await show(tester, _update(_idle));
      host.failures['updateProvider'] = 'offline';
      await tap(tester, find.text('Update now'));
      expectOne(find.text('Could not update Codex: offline.'));
      tellNow(_update(_done, at: 5));
      await tester.pumpAndSettle();
      expectNone(find.textContaining('Could not update'));
    });

    testWidgets('keeps a text generation model that is being saved while the '
        'state of an update changes', (tester) async {
      await show(tester, _update(_idle));
      final gate = host.textGenerationGates['claude-opus-5-5'] =
          Completer<void>();
      await tap(tester, find.text('Choose model'));
      await tap(tester, find.text('Claude Opus 5.5').last);
      tellNow(_update(_running));
      await tester.pumpAndSettle();
      expectOne(find.text('Updating'));
      expectOne(find.text('Claude Opus 5.5'));
      gate.complete();
      await tester.pumpAndSettle();
      expectOne(find.text('Claude Opus 5.5'));
    });

    testWidgets('follows an update that runs on the host', (tester) async {
      await show(tester, _update(_idle));
      tellNow(_update(_running));
      await tester.pumpAndSettle();
      expectOne(find.text('Updating'));
    });

    testWidgets('lets the host update providers by itself', (tester) async {
      await show(tester, _update(_idle));
      expect(host.hostSettingsValue.autoUpdateProviders, isFalse);
      await tap(tester, find.text('Advanced'));
      await tap(tester, find.byKey(const Key('auto-update-providers')));
      expect(host.hostSettingsValue.autoUpdateProviders, isTrue);
    });
  });
}
