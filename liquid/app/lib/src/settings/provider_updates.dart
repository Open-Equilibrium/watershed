import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_settings.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/host_notices.dart';
import '../session/update_rows.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

class const ProviderUpdateLine({
  super.key,
  required final HostNotices notices,
  required final String? address,
  required final HostBackend host,
  required final ProviderUpdate update,
  required final Future<void> Function() onDone,
}) extends StatelessWidget {
  Future<void> _update() async {
    await notices.update(address, host, update.instance);
    await onDone();
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: notices.asked,
    builder: (context, asked, _) {
      final ws = context.ws;
      final key = (address: address, instance: update.instance);
      final refusal = asked[key];
      final updating =
          updateActive(update) || asked.containsKey(key) && refusal == null;
      final problem = refusal == null
          ? switch (update.state) {
              .failed || .unchanged => update.message,
              _ => null,
            }
          : 'Could not update ${update.name}: $refusal';
      return Column(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space2,
        children: [
          if (update.canUpdate || updating)
            Row(
              spacing: WsMetrics.space3,
              children: [
                Expanded(
                  child: Text(switch (update.latest) {
                    final latest? =>
                      'Update available: install ${versionLabel(latest)}.',
                    null =>
                      'Update available: install the latest provider '
                          'version.',
                  }, style: smallStyle(ws.textMuted)),
                ),
                SecondaryButton(
                  label: updating ? 'Updating' : 'Update now',
                  semanticsLabel: updating
                      ? 'Updating ${update.name}'
                      : 'Update ${update.name} now',
                  onPressed: updating ? null : () => unawaited(_update()),
                  disabledReason: 'Wait until ${update.name} is updated',
                ),
              ],
            ),
          if (problem != null && !updating) WarningNotice(problem),
        ],
      );
    },
  );
}

String versionLabel(String version) =>
    version.startsWith('v') ? version : 'v$version';

class const ProviderUpdatesFold({super.key, required super.host})
    extends HostPane {
  @override
  State<ProviderUpdatesFold> createState() => _ProviderUpdatesFoldState();
}

class _ProviderUpdatesFoldState()
    extends SettingsState<ProviderUpdatesFold, BridgeHostSettings> {
  @override
  String get description => 'provider update setting';

  @override
  Future<BridgeHostSettings> load() => widget.host.hostSettings();

  void _set(bool on) {
    final patch = BridgeHostSettingsPatch(
      settleAfterOff: false,
      autoUpdateProviders: on,
    );
    save(
      patchedHostSettings(settings: settings!, patch: patch),
      (host) => host.updateHostSettings(patch),
    );
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: [
      if (settings case final current?)
        SettingsFold(
          title: 'Advanced',
          children: [
            switchSetting(
              autoUpdateProvidersText,
              key: const Key('auto-update-providers'),
              resetLabel: 'Reset automatic provider updates to default',
              defaultValue: false,
              value: current.autoUpdateProviders,
              onChanged: _set,
            ),
          ],
        ),
      if (problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}

const autoUpdateProvidersText = SettingText(
  'Automatically update provider CLIs',
  'Install newer provider CLIs when no agent is working. Needs provider '
      'update checks; pinned or manually installed CLIs are left alone.',
);
