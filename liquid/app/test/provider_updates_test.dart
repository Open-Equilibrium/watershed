import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/provider_update_pill.dart';
import 'package:liquid/src/agent/update_all_dialog.dart';
import 'package:liquid/src/entry_switch.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/host_notices.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/providers_pane.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

ProviderUpdate _update(
  UpdateState state, {
  String driver = 'codex',
  String name = 'Codex',
  int? at,
  String? message,
}) => ProviderUpdate(
  instance: driver,
  driver: driver,
  name: name,
  version: '1.3.0',
  latest: '1.4.0',
  canUpdate: state != .succeeded,
  state: state,
  finishedMs: at,
  message: message,
);

ProviderStatus _status(ProviderUpdate update) => ProviderStatus(
  removable: false,
  instance: update.instance,
  name: update.name,
  driver: 'codex',
  enabled: true,
  status: .ready,
  headline: 'Ready',
  version: update.version,
  update: update,
);

const _idle = UpdateState.idle;
const _running = UpdateState.running;

const _failed = UpdateState.failed;

final _pill = find.byKey(const Key('provider-update'));

void main() {
  Future<void> tell(
    WidgetTester tester,
    FakeAgentHost host,
    List<ProviderUpdate> updates,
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

  group('the providers page', () {
    late FakeAgentHost host;
    late HostNotices notices;

    Future<void> show(WidgetTester tester, ProviderUpdate update) {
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

    void tellNow(ProviderUpdate update) {
      host.providerStatusList = [_status(update)];
      notices.put(null, BridgeHostNotices(updates: [update]));
    }

    testWidgets('keeps a text generation model that is being saved while the '
        'state of an update changes', (tester) async {
      await show(tester, _update(_idle));
      host.gates['setTextGenerationModel'] = Completer<void>();
      await tap(tester, find.text('Choose model'));
      await tap(tester, find.text('Claude Opus 5.5').last);
      notices.put(null, BridgeHostNotices(updates: [_update(.running)]));
      await tester.pumpAndSettle();
      expectOne(find.text('Claude Opus 5.5'));
    });

    testWidgets('takes a usage access that cannot be saved back', (
      tester,
    ) async {
      await show(tester, _update(_idle));
      host.failures['changeUsageAccess'] = StateError('disk full');
      await tap(tester, find.bySemanticsLabel('Usage access for Codex'));
      final access = find.byWidgetPredicate(
        (widget) => widget is EntrySwitch && widget.name == 'Usage access',
      );
      expect(tester.widget<EntrySwitch>(access).on, isFalse);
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

    testWidgets('shows why a requested update failed', (tester) async {
      await show(tester, _update(_idle));
      host.providerStatusList = [
        _status(_update(.failed, message: 'The command timed out.')),
      ];
      await tap(tester, find.text('Update now'));
      expectOne(find.text('The command timed out.'));
      host.failures['updateProvider'] = 'offline';
      await tap(tester, find.text('Update now'));
      expectOne(find.text('Could not update Codex: offline.'));
      final done = _update(.succeeded, at: 5);
      notices.put(null, BridgeHostNotices(updates: [done]));
      await tester.pumpAndSettle();
      expectNone(find.textContaining('Could not update'));
    });
  });

  testWidgets('a dismissed failure leaves, and a success leaves by itself', (
    tester,
  ) async {
    final state = SessionState(FakeAgentHost());
    addTearDown(state.dispose);
    final pill = find.byKey(const Key('provider-update'));
    await pumpApp(
      tester,
      Scaffold(
        body: ProviderUpdatePill(
          state: state,
          onUpdates: ({required results}) {},
        ),
      ),
    );
    Future<void> tell(ProviderUpdate update) async {
      state.hostNotices.put(null, BridgeHostNotices(updates: [update]));
      await tester.pump();
    }

    await tell(_update(.running));
    await tell(_update(.failed, at: 2));
    await tap(tester, find.byTooltip('Dismiss until provider status changes'));
    expectNone(pill);
    await tell(_update(.succeeded, at: 5));
    expectOne(find.text('Codex updated: v1.3.0'));
    await tester.pump(updateSuccessShown);
    expectNone(pill);
  });

  test('dismissing a failed update leaves the other outcomes to be told', () {
    final hosts = {
      'box': [
        _update(.failed, driver: 'pi', name: 'Pi', at: 9),
        _update(.unchanged, driver: 'fx', name: 'fx', at: 4),
      ],
    };
    final newest = updateNotice(hosts, const {}, nameOf: (_) => 'box')!;
    final next = updateNotice(hosts, newest.keys, nameOf: (_) => 'box')!;
    expect(next.title, 'fx still needs an update');
  });
}
