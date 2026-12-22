import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/model_picker.dart';
import '../agent/usage_access.dart';
import '../after_build.dart';
import '../agent/usage_providers.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_model_row.dart';
import 'host_pages.dart' show fallbackModelText;
import 'host_settings_pane.dart';
import 'provider_instances.dart';
import 'provider_setup.dart';
import 'provider_updates.dart';
import 'source_control_pane.dart' show sourceControlWriterModelText;
import 'tool_approvals_section.dart';

class ProvidersPane extends HostPane {
  const ProvidersPane({
    super.key,
    required super.host,
    this.updates,
    this.onAccess,
    this.onChanged,
    this.place = 'this agent host',
    this.reveal,
  });

  final Listenable? updates;
  final ValueChanged<String>? onAccess;
  final VoidCallback? onChanged;
  final String place;
  final String? reveal;

  @override
  State<ProvidersPane> createState() => _ProvidersPaneState();
}

class _ProvidersPaneState extends HostPaneState<ProvidersPane> {
  List<BridgeProviderStatus>? _statuses;
  final _access = <String, bool>{};
  final _refused = <String, String>{};
  final _reset = <String, List<String>>{};
  final _textGeneration = GlobalKey<_TextGenerationRowState>();
  final _revealed = GlobalKey();
  late var _reveal = widget.reveal != null;
  String? _problem;
  int _reads = 0;

  void _updatesChanged() => unawaited(_readAll());

  Future<void> _readAll() async {
    unawaited(_textGeneration.currentState?.readAgain());
    await read();
  }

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
      if (_reveal) {
        _reveal = false;
        afterBuild(() {
          if (_revealed.currentContext case final shown?) {
            unawaited(Scrollable.ensureVisible(shown));
          }
        });
      }
    } on Object catch (error) {
      if (mounted && reading == _reads && _statuses == null) {
        setState(() => _problem = 'Could not read the providers: $error');
      }
    }
  }

  Future<void> _changed() async {
    widget.onChanged?.call();
    await _readAll();
  }

  Future<void> _probe(String instance) async {
    try {
      await queue((host) => host.refreshProvider(instance));
    } on Object catch (_) {}
    if (mounted) await _changed();
  }

  Future<List<String>> _using(HostBackend host, String instance) async {
    return [
      for (final (choice, setting) in [
        (await host.textGenerationModel(), textGenerationText),
        (await host.fallbackModel(), fallbackModelText),
        (await host.sourceControlWriterModel(), sourceControlWriterModelText),
      ])
        if (choice?.instance == instance) setting.title,
    ];
  }

  Future<void> _switchOff(BridgeProviderStatus status) {
    final instance = status.instance;
    return _change(status, (host) async {
      final using = await _using(host, instance);
      await host.setProviderEnabled(instance, enabled: false);
      _reset[instance] = using;
    });
  }

  Future<Object?> _change(
    BridgeProviderStatus status,
    Future<void> Function(HostBackend host) write, {
    bool probe = false,
  }) async {
    setState(() {
      _refused.remove(status.instance);
      _reset.remove(status.instance);
    });
    try {
      await queue(write);
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _refused[status.instance] =
              'Could not save ${status.name}: $error',
        );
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

  Future<void> _remove(BridgeProviderStatus status) async {
    final using = _usedNow(status.instance)..ignore();
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => FutureBuilder(
        future: using,
        builder: (context, read) => DangerDialog(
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
    final statuses = _statuses ?? const <BridgeProviderStatus>[];
    if (!mounted || statuses.any((s) => s.instance == status.instance)) return;
    _refused.remove(status.instance);
    setState(() => _problem = '$error');
  }

  void _add(List<BridgeProviderStatus> statuses) => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) => AddProviderDialog(
        statuses: statuses,
        place: widget.place,
        onAdd: (provider) async {
          await queue((host) => host.addProvider(provider));
          unawaited(_probe(provider.instance));
        },
      ),
    ),
  );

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
    spacing: WsMetrics.space5,
    children: [
      for (final status in _statuses ?? const <BridgeProviderStatus>[])
        _ProviderStatusRow(
          key: status.instance == widget.reveal
              ? _revealed
              : ValueKey(status.instance),
          host: widget.host,
          status: status,
          place: widget.place,
          problem: _refused[status.instance],
          reset: _reset[status.instance] ?? const [],
          onChanged: _changed,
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
          onModel: (model, {required added}) => unawaited(
            _change(
              status,
              (host) => added
                  ? host.addProviderModel(status.instance, model)
                  : host.removeProviderModel(status.instance, model),
            ),
          ),
          onUnusedRead: () => unawaited(
            _change(status, (host) => host.unusedHomeRead(status.instance)),
          ),
          access: _access[status.instance] ?? status.usageAccess ?? false,
          onAccess: (allowed) =>
              unawaited(_setAccess(status.instance, allowed)),
          onUpdated: read,
        ),
      if (_problem case final problem?) WarningNotice(problem, danger: true),
      if (_statuses case final statuses?
          when addableProviders(statuses).isNotEmpty)
        SettingRow.text(
          addProviderText,
          control: SecondaryButton(
            focusable: true,
            label: 'Add…',
            semanticsLabel: 'Add provider',
            onPressed: () => _add(statuses),
          ),
        ),
      _TextGenerationRow(key: _textGeneration, host: widget.host),
      ToolApprovalsSection(host: widget.host),
      ProviderUpdatesFold(host: widget.host),
    ],
  );
}

class _TextGenerationRow extends HostPane {
  const _TextGenerationRow({super.key, required super.host});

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
    required this.place,
    required this.problem,
    required this.reset,
    required this.onChanged,
    required this.onEnabled,
    required this.onRemove,
    required this.onModel,
    required this.onUnusedRead,
  });

  final HostBackend host;
  final Future<void> Function() onUpdated;
  final BridgeProviderStatus status;
  final bool access;
  final ValueChanged<bool> onAccess;
  final String place;
  final String? problem;
  final List<String> reset;
  final Future<void> Function() onChanged;
  final ValueChanged<bool> onEnabled;
  final VoidCallback onRemove;
  final void Function(String model, {required bool added}) onModel;
  final VoidCallback onUnusedRead;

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
        if (reset.isNotEmpty)
          Semantics(
            liveRegion: true,
            child: Text(
              'Reset because they used ${status.name}: ${reset.join(', ')}.',
              style: smallStyle(ws.textMuted),
            ),
          ),
        if (status.unusedHome case final unused?)
          WarningNotice(
            unusedHomeText(unused),
            info: true,
            actions: [
              SecondaryButton(
                focusable: true,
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
            onChanged: onChanged,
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
  addProviderText,
  textGenerationText,
  toolApprovalsText,
  autoUpdateProvidersText,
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
