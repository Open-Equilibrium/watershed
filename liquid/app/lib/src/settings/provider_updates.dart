import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/host_notices.dart';
import '../rust/api/host_settings.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

class ProviderUpdateLine extends StatefulWidget {
  const ProviderUpdateLine({
    super.key,
    required this.host,
    required this.update,
    required this.onDone,
  });

  final HostBackend host;
  final BridgeProviderUpdate update;
  final Future<void> Function() onDone;

  @override
  State<ProviderUpdateLine> createState() => _ProviderUpdateLineState();
}

class _ProviderUpdateLineState extends State<ProviderUpdateLine> {
  var _asked = false;
  String? _problem;

  Future<void> _update() async {
    setState(() {
      _asked = true;
      _problem = null;
    });
    try {
      await widget.host.updateProvider(widget.update.instance);
      if (mounted) await widget.onDone();
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _problem = 'Could not update ${widget.update.name}: $error',
        );
      }
    } finally {
      if (mounted) setState(() => _asked = false);
    }
  }

  @override
  void didUpdateWidget(ProviderUpdateLine oldWidget) {
    super.didUpdateWidget(oldWidget);
    final before = oldWidget.update;
    final BridgeProviderUpdate(:state, :finishedMs) = widget.update;
    if (state != before.state || finishedMs != before.finishedMs) {
      _problem = null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final update = widget.update;
    final updating =
        _asked ||
        update.state == BridgeUpdateState.queued ||
        update.state == BridgeUpdateState.running;
    final problem =
        _problem ??
        switch (update.state) {
          BridgeUpdateState.failed ||
          BridgeUpdateState.unchanged => update.message,
          _ => null,
        };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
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
  }
}

String versionLabel(String version) =>
    version.startsWith('v') ? version : 'v$version';

class ProviderUpdatesFold extends HostPane {
  const ProviderUpdatesFold({super.key, required super.host});

  @override
  State<ProviderUpdatesFold> createState() => _ProviderUpdatesFoldState();
}

class _ProviderUpdatesFoldState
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
      applyHostSettingsPatch(settings!, patch),
      (host) => host.updateHostSettings(patch),
    );
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (settings case final current?)
        AdvancedFold(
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
