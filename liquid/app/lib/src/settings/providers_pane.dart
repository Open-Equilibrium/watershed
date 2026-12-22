import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/model_picker.dart';
import '../agent/usage_access.dart';
import '../agent/usage_providers.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_model_row.dart';
import 'host_settings_pane.dart';
import 'limit_sources_section.dart';
import 'provider_updates.dart';
import 'tool_approvals_section.dart';

class ProvidersPane extends HostPane {
  const ProvidersPane({
    super.key,
    required super.host,
    this.updates,
    this.onAccess,
  });

  final Listenable? updates;
  final ValueChanged<String>? onAccess;

  @override
  State<ProvidersPane> createState() => _ProvidersPaneState();
}

class _ProvidersPaneState extends HostPaneState<ProvidersPane> {
  List<BridgeProviderStatus>? _statuses;
  final _access = <String, bool>{};
  String? _problem;
  int _reads = 0;

  void _updatesChanged() => unawaited(read());

  @override
  void initState() {
    super.initState();
    widget.updates?.addListener(_updatesChanged);
  }

  @override
  void didUpdateWidget(ProvidersPane oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (identical(oldWidget.updates, widget.updates)) return;
    oldWidget.updates?.removeListener(_updatesChanged);
    widget.updates?.addListener(_updatesChanged);
  }

  @override
  void dispose() {
    widget.updates?.removeListener(_updatesChanged);
    super.dispose();
  }

  @override
  Future<void> read() async {
    final reading = ++_reads;
    try {
      final statuses = await widget.host.providerStatuses();
      if (!mounted || reading != _reads) return;
      setState(() {
        _problem = null;
        _statuses = statuses;
      });
    } on Object catch (error) {
      if (mounted && reading == _reads && _statuses == null) {
        setState(() => _problem = 'Could not read the providers: $error');
      }
    }
  }

  Future<void> _setAccess(String instance, bool allowed) async {
    setState(() {
      _access[instance] = allowed;
      _problem = null;
    });
    final tell = widget.onAccess;
    String? problem;
    try {
      await queue((host) => host.changeUsageAccess(instance, allowed: allowed));
      tell?.call(instance);
    } on Object catch (error) {
      problem = 'Could not save usage access: $error';
    }
    if (!mounted) return;
    await read();
    if (!mounted) return;
    setState(() {
      _problem = problem ?? _problem;
      if (_access[instance] == allowed) _access.remove(instance);
    });
  }

  @override
  Widget build(BuildContext context) => SettingsPane(
    title: 'Providers',
    spacing: WsMetrics.space4,
    children: [
      for (final status in _statuses ?? const <BridgeProviderStatus>[])
        _ProviderStatusRow(
          key: ValueKey(status.instance),
          host: widget.host,
          status: status,
          access: _access[status.instance] ?? status.usageAccess ?? false,
          onAccess: (allowed) =>
              unawaited(_setAccess(status.instance, allowed)),
          onUpdated: read,
        ),
      if (_problem case final problem?) WarningNotice(problem, danger: true),
      LimitSourcesSection(host: widget.host),
      _TextGenerationRow(host: widget.host),
      ToolApprovalsSection(host: widget.host),
      ProviderUpdatesFold(host: widget.host),
    ],
  );
}

class _TextGenerationRow extends HostPane {
  const _TextGenerationRow({required super.host});

  @override
  State<_TextGenerationRow> createState() => _TextGenerationRowState();
}

class _TextGenerationRowState extends HostModelRowState<_TextGenerationRow> {
  static const _default = BridgeModelChoice(
    instance: 'codex',
    model: 'gpt-6-luna',
    optionIds: [],
    values: [],
  );

  @override
  String get what => 'text generation model';

  @override
  Future<BridgeModelChoice?> load(HostBackend host) =>
      host.textGenerationModel();

  @override
  Future<void> store(HostBackend host, BridgeModelChoice? next) =>
      host.setTextGenerationModel(next ?? _default);

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      SettingRow.text(
        textGenerationText,
        reset: switch (choice) {
          final choice?
              when choice.instance != _default.instance ||
                  choice.model != _default.model =>
            SettingResetIcon(
              label: 'Reset text generation model to default',
              onPressed: () => unawaited(choose(_default)),
            ),
          _ => null,
        },
        below: switch (providers) {
          final offered? => ModelMenu(
            providers: offered,
            favorites: favorites,
            choice: choice,
            onChanged: (next) => unawaited(choose(next)),
            onFavorite: (model) => unawaited(star(model)),
          ),
          null when problem == null => const LoadingRow(),
          null => null,
        },
      ),
      if (problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}

class _ProviderStatusRow extends StatelessWidget {
  const _ProviderStatusRow({
    super.key,
    required this.host,
    required this.status,
    required this.access,
    required this.onAccess,
    required this.onUpdated,
  });

  final HostBackend host;
  final Future<void> Function() onUpdated;
  final BridgeProviderStatus status;
  final bool access;
  final ValueChanged<bool> onAccess;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final dot = switch (status.status) {
      BridgeProviderStatusKey.ready => ws.success,
      BridgeProviderStatusKey.warning => ws.warning,
      BridgeProviderStatusKey.error => ws.danger,
      BridgeProviderStatusKey.disabled => ws.textFaint,
      BridgeProviderStatusKey.neutral => ws.textMuted,
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space2,
      children: [
        Row(
          spacing: WsMetrics.space2,
          children: [
            Text(
              status.name,
              style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
            ),
            if (status.version case final version?)
              Text(version, style: smallStyle(ws.textMuted)),
          ],
        ),
        Row(
          spacing: WsMetrics.space2,
          children: [
            DecoratedBox(
              decoration: BoxDecoration(color: dot, shape: BoxShape.circle),
              child: const SizedBox.square(dimension: 6),
            ),
            Text(status.headline),
            if (status.detail case final detail?)
              Flexible(child: Text(detail, style: smallStyle(ws.textMuted))),
          ],
        ),
        if (status.update case final update?)
          ProviderUpdateLine(host: host, update: update, onDone: onUpdated),
        if (providerOfDriver(status.driver) != null)
          Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(
                child: ExcludeSemantics(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text('Usage access'),
                      Text(
                        usageAccessDetail(status.driver),
                        style: smallStyle(ws.textMuted),
                      ),
                    ],
                  ),
                ),
              ),
              EntrySwitch(
                name: 'Usage access',
                label: 'Usage access for ${status.name}',
                note: usageAccessDetail(status.driver),
                on: access,
                markOnly: true,
                onChanged: onAccess,
              ),
            ],
          ),
      ],
    );
  }
}

const textGenerationText = SettingText(
  'Text generation',
  'For thread titles and other generated text.',
);

const providersTexts = [
  limitSourcesText,
  textGenerationText,
  toolApprovalsText,
  autoUpdateProvidersText,
];
