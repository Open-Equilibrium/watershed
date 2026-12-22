import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/model_picker.dart';
import '../agent/usage_access.dart';
import '../agent/usage_providers.dart';
import '../controls.dart';
import '../entry_switch.dart';
import '../rust/api/session.dart';
import '../session/model_favorites.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

class ProvidersPane extends HostPane {
  const ProvidersPane({super.key, required super.host, this.onAccess});

  final ValueChanged<String>? onAccess;

  @override
  State<ProvidersPane> createState() => _ProvidersPaneState();
}

class _ProvidersPaneState extends HostPaneState<ProvidersPane> {
  static const _defaultChoice = BridgeModelChoice(
    instance: 'codex',
    model: 'gpt-6-luna',
    optionIds: [],
    values: [],
  );

  List<BridgeProvider>? _providers;
  List<BridgeProviderStatus>? _statuses;
  List<BridgeModelFavorite> _favorites = const [];
  BridgeModelChoice? _choice;
  final _access = <String, bool>{};
  String? _problem;
  int _generation = 0;

  Future<void> _star(BridgeModelFavorite model) async {
    final next = toggleModelFavorite(_favorites, model);
    setState(() {
      _favorites = next;
      _problem = null;
    });
    try {
      await queue((host) => host.setFavorites(next));
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not save the favorite models: $error');
      }
    }
  }

  @override
  Future<void> read() async {
    try {
      final providers = await widget.host.providers();
      final statuses = await widget.host.providerStatuses();
      final choice = await widget.host.textGenerationModel();
      final favorites = await widget.host.favorites();
      if (!mounted) return;
      setState(() {
        if (_providers == null) _problem = null;
        _providers = providers;
        _statuses = statuses;
        _choice = choice;
        _favorites = favorites;
      });
    } on Object catch (error) {
      if (mounted && _providers == null) {
        setState(
          () => _problem = 'Could not read the text generation model: $error',
        );
      }
    }
  }

  Future<void> _set(BridgeModelChoice next) async {
    final generation = ++_generation;
    setState(() {
      _choice = next;
      _problem = null;
    });
    try {
      await queue((host) => host.setTextGenerationModel(next));
    } on Object catch (error) {
      if (mounted && generation == _generation) {
        setState(
          () => _problem = 'Could not save the text generation model: $error',
        );
      }
    }
  }

  Future<void> _setAccess(String instance, bool allowed) async {
    setState(() {
      _access[instance] = allowed;
      _problem = null;
    });
    final tell = widget.onAccess;
    try {
      await queue((host) => host.changeUsageAccess(instance, allowed: allowed));
      tell?.call(instance);
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not save usage access: $error');
      }
    }
    if (!mounted) return;
    await read();
    if (mounted && _access[instance] == allowed) {
      setState(() => _access.remove(instance));
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return SettingsPane(
      title: 'Providers',
      spacing: WsMetrics.space4,
      children: [
        for (final status in _statuses ?? const <BridgeProviderStatus>[])
          _ProviderStatusRow(
            status: status,
            access: _access[status.instance] ?? status.usageAccess ?? false,
            onAccess: (allowed) =>
                unawaited(_setAccess(status.instance, allowed)),
          ),
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              textGenerationText.title,
              style: uiStyle(ws.text, WsMetrics.fwSemibold),
            ),
            if (_choice case final choice?
                when choice.instance != _defaultChoice.instance ||
                    choice.model != _defaultChoice.model)
              SettingResetIcon(
                label: 'Reset text generation model to default',
                onPressed: () => unawaited(_set(_defaultChoice)),
              ),
          ],
        ),
        Text(textGenerationText.description, style: compactStyle(ws.textMuted)),
        if (_providers case final providers?)
          ModelMenu(
            providers: providers,
            favorites: _favorites,
            choice: _choice,
            onChanged: (next) => unawaited(_set(next)),
            onFavorite: (model) => unawaited(_star(model)),
          )
        else
          Text('Reading the models…', style: smallStyle(ws.textFaint)),
        if (_problem case final problem?) WarningNotice(problem, danger: true),
      ],
    );
  }
}

class _ProviderStatusRow extends StatelessWidget {
  const _ProviderStatusRow({
    required this.status,
    required this.access,
    required this.onAccess,
  });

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

const providersTexts = [textGenerationText];
