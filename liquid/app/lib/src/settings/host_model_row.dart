import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/model_picker.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

const textGenerationText = SettingText(
  'Text generation',
  'For thread titles and other generated text.',
);

const fallbackModelText = SettingText(
  'Fallback model',
  "Used for new threads when the default model's provider is out of usage.",
);

const sourceControlWriterModelText = SettingText(
  'Source control writer model',
  'Model for commit messages, pull request text, and branch or bookmark names. When disabled, use the text generation model.',
);

const _default = BridgeModelChoice(
  instance: 'codex',
  model: 'gpt-6-luna',
  optionIds: [],
  values: [],
);

enum HostModel(final SettingText text, final String what) {
  generation(textGenerationText, 'text generation model'),
  fallback(fallbackModelText, 'fallback model'),
  writer(sourceControlWriterModelText, 'source control writer model');

  Future<BridgeModelChoice?> load(HostBackend host) => switch (this) {
    .generation => host.textGenerationModel(),
    .fallback => host.fallbackModel(),
    .writer => host.sourceControlWriterModel(),
  };

  Future<void> store(HostBackend host, BridgeModelChoice? next) =>
      switch (this) {
        .generation => host.setTextGenerationModel(next ?? _default),
        .fallback => host.setFallbackModel(next),
        .writer => host.setSourceControlWriterModel(next),
      };
}

class const HostModelRow({
  super.key,
  required super.host,
  required final HostModel model,
}) extends HostPane {
  @override
  State<HostModelRow> createState() => HostModelRowState();
}

class HostModelRowState() extends HostPaneState<HostModelRow> {
  List<BridgeProvider>? providers;
  List<BridgeModelFavorite> favorites = const [];
  BridgeModelChoice? choice;
  String? problem;
  int _chosen = 0;
  int _reads = 0;

  late final model = widget.model;

  Future<BridgeModelChoice?> _load(HostBackend host) => model.load(host);

  @override
  Future<void> read() async {
    final (reading, chosenBefore) = (++_reads, _chosen);
    try {
      final (listed, starred, chosen) = await (
        widget.host.providers(),
        widget.host.favorites(),
        _load(widget.host),
      ).wait;
      if (!mounted || reading != _reads) return;
      setState(() {
        if (providers == null) problem = null;
        providers = listed;
        favorites = starred;
        if (chosenBefore == _chosen) choice = chosen;
      });
    } on Object catch (error) {
      if (mounted && providers == null) {
        setState(() => problem = 'Could not read the ${model.what}: $error');
      }
    }
  }

  Future<void> choose(BridgeModelChoice? next) async {
    final chosen = ++_chosen;
    setState(() {
      choice = next;
      problem = null;
    });
    try {
      await queue((host) => model.store(host, next));
    } on Object catch (error) {
      if (mounted && chosen == _chosen) {
        setState(() => problem = 'Could not save the ${model.what}: $error');
      }
    }
  }

  Future<void> star(BridgeModelFavorite model) async {
    final next = toggleModelFavorite(favorites, model);
    setState(() => favorites = next);
    try {
      await queue((host) => host.setFavorites(next));
    } on Object catch (error) {
      if (mounted) {
        setState(() => problem = 'Could not save the favorite models: $error');
      }
    }
  }

  Widget? _menu({String unset = 'Choose model'}) => switch (providers) {
    final offered? => ModelMenu(
      providers: offered,
      favorites: favorites,
      choice: choice,
      unset: unset,
      onChanged: (next) => unawaited(choose(next)),
      onFavorite: (model) => unawaited(star(model)),
    ),
    null => null,
  };

  List<Widget> _rows() {
    final current = choice;
    final reset = model == .generation ? _default : null;
    final changed =
        current != null &&
        (current.instance != reset?.instance || current.model != reset?.model);
    return [
      SettingRow.text(
        model.text,
        reset: changed
            ? SettingResetIcon(
                label: 'Reset ${model.what} to default',
                onPressed: () => unawaited(choose(reset)),
              )
            : null,
        below: reset == null
            ? _menu(unset: 'None')
            : _menu() ?? (problem == null ? const LoadingRow() : null),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .start,
    children: [
      ..._rows(),
      if (problem case final problem?) WarningNotice(problem, danger: true),
    ],
  );
}

class const WriterModelRow({super.key, required super.host})
    extends HostModelRow {
  this : super(model: .writer);

  @override
  State<HostModelRow> createState() => _WriterModelRowState();
}

class _WriterModelRowState() extends HostModelRowState {
  BridgeModelChoice? _textGeneration;

  @override
  Future<BridgeModelChoice?> _load(HostBackend host) async {
    _textGeneration = await host.textGenerationModel();
    return model.load(host);
  }

  @override
  List<Widget> _rows() {
    final generation = _textGeneration;
    final enabled = choice != null;
    return [
      switchSetting(
        model.text,
        key: const Key('source-control-writer-switch'),
        value: enabled,
        onChanged: generation == null && !enabled
            ? null
            : (on) => unawaited(choose(on ? generation : null)),
      ),
      if (enabled)
        if (_menu() case final menu?)
          Padding(
            padding: const .only(bottom: WsMetrics.space5),
            child: menu,
          ),
    ];
  }
}
