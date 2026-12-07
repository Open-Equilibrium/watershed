import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/start_page.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

/// T3 Code's Providers page with its Text generation section: the model T3 Code uses for thread
/// titles and other generated text, saved as T3's text generation setting.
class ProvidersPane extends StatefulWidget {
  const ProvidersPane({super.key, required this.host});

  final HostBackend host;

  @override
  State<ProvidersPane> createState() => _ProvidersPaneState();
}

class _ProvidersPaneState extends State<ProvidersPane> {
  List<BridgeProvider>? _providers;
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
      final choice = await widget.host.textGenerationModel();
      final favorites = await widget.host.favorites();
      if (!mounted) return;
      setState(() {
        _providers = providers;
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
          Text(
            'Text generation',
            style: TextStyle(
              fontSize: WsMetrics.fsUi,
              fontWeight: WsMetrics.fwSemibold,
              color: ws.text,
            ),
          ),
          Text(
            'For thread titles and other generated text.',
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
