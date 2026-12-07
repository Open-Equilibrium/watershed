import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/start_page.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

/// T3 Code's Providers page with its Text generation section: the model T3 Code uses for thread
/// titles and other generated text, saved as T3's text generation setting.
class ProvidersPane extends StatefulWidget {
  const ProvidersPane({super.key, required this.host});

  final HostBackend host;

  @override
  State<ProvidersPane> createState() => _ProvidersPaneState();
}

class _ProvidersPaneState extends State<ProvidersPane> {
  /// T3 Code's default text generation model: Codex's `gpt-6-luna`.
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
  String? _problem;
  int _generation = 0;
  Future<void> _saves = Future.value();

  Future<void> _star(BridgeModelFavorite model) async {
    final next = toggleModelFavorite(_favorites, model);
    setState(() {
      _favorites = next;
      _problem = null;
    });
    try {
      await widget.host.setFavorites(next);
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not save the favorite models: $error');
      }
    }
  }

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    try {
      final providers = await widget.host.providers();
      final statuses = await widget.host.providerStatuses();
      final choice = await widget.host.textGenerationModel();
      final favorites = await widget.host.favorites();
      if (!mounted) return;
      setState(() {
        _providers = providers;
        _statuses = statuses;
        _choice = choice;
        _favorites = favorites;
      });
    } on Object catch (error) {
      if (mounted) {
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
    final save = _saves.then((_) => widget.host.setTextGenerationModel(next));
    _saves = save.catchError((_) {});
    try {
      await save;
    } on Object catch (error) {
      if (mounted && generation == _generation) {
        setState(
          () => _problem = 'Could not save the text generation model: $error',
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space6,
        WsMetrics.space5,
        WsMetrics.space6,
        WsMetrics.space5,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space4,
        children: [
          Text(
            'Providers',
            style: Theme.of(context).textTheme.titleMedium
                ?.copyWith(fontWeight: WsMetrics.fwSemibold),
          ),
          for (final status in _statuses ?? const <BridgeProviderStatus>[])
            _ProviderStatusRow(status: status),
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                textGenerationText.title,
                style: TextStyle(
                  fontSize: WsMetrics.fsUi,
                  fontWeight: WsMetrics.fwSemibold,
                  color: ws.text,
                ),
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
          Text(
            textGenerationText.description,
            style: TextStyle(
              fontSize: WsMetrics.fsCompact,
              color: ws.textMuted,
            ),
          ),
          if (_providers case final providers?)
            ModelMenu(
              providers: providers,
              favorites: _favorites,
              choice: _choice,
              onChanged: (next) => unawaited(_set(next)),
              onFavorite: (model) => unawaited(_star(model)),
            )
          else
            Text(
              'Reading the models…',
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textFaint,
              ),
            ),
          if (_problem case final problem?)
            WarningNotice(problem, danger: true),
        ],
      ),
    );
  }
}

/// One provider instance: its name and version, then the status T3 Code shows for it, with a dot
/// and the words, so the state never relies on colour alone.
class _ProviderStatusRow extends StatelessWidget {
  const _ProviderStatusRow({required this.status});

  final BridgeProviderStatus status;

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
              Text(
                version,
                style: TextStyle(
                  color: ws.textMuted,
                  fontSize: WsMetrics.fsSmall,
                ),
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
              Flexible(
                child: Text(
                  detail,
                  style: TextStyle(
                    color: ws.textMuted,
                    fontSize: WsMetrics.fsSmall,
                  ),
                ),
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

/// The settings of this page that the Settings search finds.
const providersTexts = [textGenerationText];
