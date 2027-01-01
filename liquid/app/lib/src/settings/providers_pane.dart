import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/usage_access.dart';
import '../after_build.dart';
import '../agent/usage_providers.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/backend.dart';
import '../session/host_notices.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'host_model_row.dart';
import 'host_setting_list.dart';
import 'host_settings_pane.dart';
import 'setting_list.dart';
import 'limit_sources_section.dart';
import 'provider_instances.dart';
import 'provider_setup.dart';
import 'provider_updates.dart';
import 'tool_approvals_section.dart';

class const ProvidersPane({
  super.key,
  required super.host,
  final HostNotices? notices,
  final String? address,
  final Widget? top,
  final ValueChanged<String>? onAccess,
  final VoidCallback? onChanged,
  final ValueChanged<String>? report,
  final String place = 'this agent host',
  final String? reveal,
}) extends HostPane {
  @override
  State<ProvidersPane> createState() => _ProvidersPaneState();
}

class _ProvidersPaneState() extends HostPaneState<ProvidersPane> {
  late final _providers = hold('providers', _read, quiet: true);
  final _access = <String, bool>{};
  final _refused = <String, String>{};
  final _unchecked = <String, Object>{};
  final _reset = <String, List<String>>{};
  final _textGeneration = GlobalKey<HostPaneState>();
  final _revealed = GlobalKey();
  late var _reveal = widget.reveal != null;
  late var _notices = widget.notices ?? HostNotices();

  void _updatesChanged() => unawaited(_readAll());

  Future<void> _readAll() async {
    unawaited(_textGeneration.currentState?.readAgain());
    await _providers.read();
  }

  @override
  void initState() {
    super.initState();
    _notices.updates.addListener(_updatesChanged);
  }

  @override
  void didUpdateWidget(ProvidersPane oldWidget) {
    super.didUpdateWidget(oldWidget);
    final next = widget.notices ?? _notices;
    if (identical(next, _notices)) return;
    _notices.updates.removeListener(_updatesChanged);
    _notices = next..updates.addListener(_updatesChanged);
  }

  @override
  void dispose() {
    _notices.updates.removeListener(_updatesChanged);
    super.dispose();
  }

  Future<List<ProviderStatus>> _read() async {
    final statuses = await widget.host.providerStatuses();
    if (_reveal) {
      _reveal = false;
      afterBuild(() {
        if (_revealed.currentContext case final shown?) {
          unawaited(Scrollable.ensureVisible(shown));
        }
      });
    }
    return statuses;
  }

  Future<void> _changed() async {
    widget.onChanged?.call();
    await _readAll();
  }

  Future<void> _probe(String instance) async {
    Object? failed;
    try {
      await queue((host) => host.refreshProvider(instance));
    } on Object catch (error) {
      failed = error;
    }
    if (!mounted) return;
    setState(() {
      _unchecked.remove(instance);
      if (failed != null) _unchecked[instance] = failed;
    });
    await _changed();
  }

  Future<List<String>> _using(HostBackend host, String instance) async {
    return [
      for (final model in HostModel.values)
        if ((await model.load(host))?.instance == instance) model.text.title,
    ];
  }

  Future<void> _switchOff(ProviderStatus status) {
    final instance = status.instance;
    return _change(status, (host) async {
      final using = await _using(host, instance);
      await host.setProviderEnabled(instance, enabled: false);
      _reset[instance] = using;
    });
  }

  Future<Object?> _change(
    ProviderStatus status,
    Future<void> Function(HostBackend host) write, {
    bool probe = false,
  }) async {
    final report = widget.report;
    final address = widget.address;
    _providers.problem = null;
    _refused.remove(status.instance);
    _unchecked.remove(status.instance);
    _reset.remove(status.instance);
    try {
      await queue(write);
    } on Object catch (error) {
      final failure = 'Could not save ${status.name}: $error';
      if (mounted && widget.address == address) {
        setState(() => _refused[status.instance] = failure);
      } else {
        report?.call(failure);
      }
      return error;
    }
    if (mounted) await (probe ? _probe(status.instance) : _changed());
    return null;
  }

  Future<List<String>> _usedNow(String instance) async {
    var using = const <String>[];
    await queue((host) async => using = await _using(host, instance));
    return using;
  }

  Future<void> _remove(ProviderStatus status) async {
    final using = _usedNow(status.instance)..ignore();
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => FutureBuilder(
        future: using,
        builder: (context, read) => DangerDialog(
          cancelFirst: true,
          title: 'Remove the ${status.name} provider instance?',
          action: read.hasData ? 'Delete instance' : null,
          children: [
            for (final text in _removal(status.driver, widget.place))
              Text(text, style: DangerDialog.text(context)),
            if (read.data case final using? when using.isNotEmpty)
              Text(
                'These settings use it and will be reset: ${using.join(', ')}.',
                style: DangerDialog.text(context),
              ),
            if (read.error case final error?)
              WarningNotice(
                'Could not read which settings use it: $error',
                danger: true,
              ),
          ],
        ),
      ),
    );
    if (confirmed != true || !mounted) return;
    final error = await _change(
      status,
      (host) => host.removeProvider(status.instance),
    );
    if (error == null || !mounted) return;
    await _changed();
    final statuses = _providers.value ?? const <ProviderStatus>[];
    if (!mounted || statuses.any((s) => s.instance == status.instance)) return;
    _refused.remove(status.instance);
    _providers.problem = '$error';
  }

  void _add(List<ProviderStatus> statuses) => unawaited(
    askProvider(
      context,
      statuses: statuses,
      place: widget.place,
      onAdd: (provider) async {
        await queue((host) => host.addProvider(provider));
        unawaited(_probe(provider.instance));
      },
    ),
  );

  Future<void> _setAccess(String instance, bool allowed) async {
    setState(() {
      _access[instance] = allowed;
      _providers.problem = null;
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
    await _providers.read();
    if (!mounted) return;
    setState(() {
      if (problem != null) _providers.problem = problem;
      if (_access[instance] == allowed) _access.remove(instance);
    });
  }

  @override
  Widget build(BuildContext context) => SettingsPane(
    title: 'Providers',
    spacing: WsMetrics.space5,
    children: [
      ?widget.top,
      for (final status in _providers.value ?? const <ProviderStatus>[])
        _ProviderStatusRow(
          key: status.instance == widget.reveal
              ? _revealed
              : ValueKey(status.instance),
          host: widget.host,
          notices: _notices,
          address: widget.address,
          status: status,
          place: widget.place,
          problem:
              _refused[status.instance] ??
              switch (_unchecked[status.instance]) {
                final error? => 'Could not refresh ${status.name}: $error',
                null => null,
              },
          reset: _reset[status.instance] ?? const [],
          onSetUp: () => _probe(status.instance),
          onEnabled: (enabled) => unawaited(
            enabled
                ? _change(
                    status,
                    (host) =>
                        host.setProviderEnabled(status.instance, enabled: true),
                    probe: true,
                  )
                : _switchOff(status),
          ),
          onRemove: () => unawaited(_remove(status)),
          onModel: (model, {required added}) async =>
              await _change(
                status,
                (host) => added
                    ? host.addProviderModel(status.instance, model)
                    : host.removeProviderModel(status.instance, model),
              ) ==
              null,
          onUnusedRead: () => unawaited(
            _change(status, (host) => host.unusedHomeRead(status.instance)),
          ),
          access: _access[status.instance] ?? status.usageAccess ?? false,
          onAccess: (allowed) =>
              unawaited(_setAccess(status.instance, allowed)),
          onUpdated: _providers.read,
        ),
      if (_providers.problem case final problem?)
        WarningNotice(problem, danger: true),
      if (_providers.value case final statuses?
          when addableProviders(statuses).isNotEmpty)
        SettingRow.text(
          addProviderText,
          control: SecondaryButton(
            label: 'Add…',
            semanticsLabel: 'Add provider',
            onPressed: () => _add(statuses),
          ),
        ),
      LimitSourcesSection(host: widget.host),
      HostModelRow(key: _textGeneration, host: widget.host, model: .generation),
      ToolApprovalsSection(host: widget.host),
      HostSettingList(
        host: widget.host,
        name: 'provider update setting',
        groups: providerUpdateSettings,
      ),
    ],
  );
}

class const _ProviderStatusRow({
  super.key,
  required final HostNotices notices,
  required final String? address,
  required final HostBackend host,
  required final ProviderStatus status,
  required final bool access,
  required final ValueChanged<bool> onAccess,
  required final Future<void> Function() onUpdated,
  required final String place,
  required final String? problem,
  required final List<String> reset,
  required final Future<void> Function() onSetUp,
  required final ValueChanged<bool> onEnabled,
  required final VoidCallback onRemove,
  required final Future<bool> Function(String model, {required bool added})
  onModel,
  required final VoidCallback onUnusedRead,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final dot = switch (status.status) {
      .ready => ws.success,
      .warning => ws.warning,
      .error => ws.danger,
      .disabled => ws.textFaint,
      .neutral => ws.textMuted,
    };
    final resetFor =
        'Reset because they used ${status.name}: ${reset.join(', ')}.';
    return Column(
      crossAxisAlignment: .start,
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
            const Spacer(),
            if (status.removable)
              LiquidIconButton(
                icon: LucideIcons.trash,
                tooltip: 'Delete instance ${status.instance}',
                onPressed: onRemove,
              ),
            EntrySwitch(
              name: 'Enable ${status.name}',
              label: 'Enable ${status.name}',
              on: status.enabled,
              markOnly: true,
              onChanged: onEnabled,
            ),
          ],
        ),
        Row(
          spacing: WsMetrics.space2,
          children: [
            DecoratedBox(
              decoration: BoxDecoration(color: dot, shape: .circle),
              child: const SizedBox.square(dimension: 6),
            ),
            Text(status.headline),
            if (status.detail case final detail?)
              Flexible(child: Text(detail, style: smallStyle(ws.textMuted))),
          ],
        ),
        if (status.update case final update?)
          ProviderUpdateLine(
            notices: notices,
            address: address,
            host: host,
            update: update,
            onDone: onUpdated,
          ),
        if (reset.isNotEmpty)
          Told(
            resetFor,
            child: Text(resetFor, style: smallStyle(ws.textMuted)),
          ),
        if (status.unusedHome case final unused?)
          WarningNotice(
            unusedHomeText(unused),
            info: true,
            actions: [
              SecondaryButton(
                label: 'Got it',
                semanticsLabel:
                    'Got it, ${status.name} does not use ${unused.folder}',
                onPressed: onUnusedRead,
              ),
            ],
          ),
        if (status.setup case final offer?)
          ProviderSetupLines(
            host: host,
            status: status,
            offer: offer,
            place: place,
            onFinished: onSetUp,
          ),
        if (status.customModels case final models?)
          CustomModels(
            models: models,
            onAdd: (model) => onModel(model, added: true),
            onRemove: (model) => onModel(model, added: false),
          ),
        if (problem case final problem?) WarningNotice(problem, danger: true),
        if (providerOfDriver(status.driver) != null)
          Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(
                child: ExcludeSemantics(
                  child: Column(
                    crossAxisAlignment: .start,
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

final providersTexts = [
  addProviderText,
  limitSourcesText,
  textGenerationText,
  toolApprovalsText,
  ...providerUpdateSettings.texts,
];

List<String> _removal(String driver, String place) {
  const gone = 'Its threads can no longer continue on it.';
  final (deleted, kept) = switch (driver) {
    'claudeAgent' => (
      'prompt history, pasted text and images, usage reports',
      'threads',
    ),
    'codex' => ('prompt history', 'threads, memories, attachments'),
    _ => (null, null),
  };
  if (deleted == null) return ['$gone Its sign-in and files on $place stay.'];
  return [
    gone,
    'This deletes what it kept outside its own folder on $place: $deleted, '
        'caches, logs and state. It cannot be undone.',
    'Its own folder, $kept and sign-in stay, and any file Liquid does not '
        'know.',
  ];
}
