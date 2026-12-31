import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/model_picker.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import '../setting_text.dart';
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

  BridgeModelChoice? get standard => this == .generation ? _default : null;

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
  State<HostModelRow> createState() => _HostModelRowState();
}

typedef _Models = ({
  List<BridgeProvider> offered,
  List<BridgeModelFavorite> favorites,
  BridgeModelChoice? choice,
  BridgeModelChoice? followed,
});

class _HostModelRowState() extends HostPaneState<HostModelRow> {
  late final _models = hold(widget.model.what, _read, quiet: true);

  Future<_Models> _read() async {
    final host = widget.host;
    final (offered, favorites, choice, followed) = await (
      host.providers(),
      host.favorites(),
      widget.model.load(host),
      widget.model == .writer
          ? host.textGenerationModel()
          : Future<BridgeModelChoice?>.value(),
    ).wait;
    return (
      offered: offered,
      favorites: favorites,
      choice: choice,
      followed: followed,
    );
  }

  void _choose(_Models now, BridgeModelChoice? next) => unawaited(
    _models.change((
      offered: now.offered,
      favorites: now.favorites,
      choice: next,
      followed: now.followed,
    ), () => queue((host) => widget.model.store(host, next))),
  );

  void _star(_Models now, BridgeModelFavorite model) {
    final next = toggleModelFavorite(now.favorites, model);
    unawaited(
      _models.change(
        (
          offered: now.offered,
          favorites: next,
          choice: now.choice,
          followed: now.followed,
        ),
        () => queue((host) => host.setFavorites(next)),
        name: 'favorite models',
      ),
    );
  }

  bool _changed(BridgeModelChoice? choice) =>
      choice != null &&
      (choice.instance, choice.model) !=
          (widget.model.standard?.instance, widget.model.standard?.model);

  @override
  Widget build(BuildContext context) {
    final HostModel(:text, :what, :standard) = widget.model;
    final follows = widget.model == .writer;
    final now = _models.value;
    final choice = now?.choice;
    final following = follows && choice == null;
    return Column(
      crossAxisAlignment: .start,
      children: [
        SettingRow.text(
          text,
          reset: now != null && _changed(choice)
              ? SettingResetIcon(
                  label: 'Reset $what to default',
                  onPressed: () => _choose(now, standard),
                )
              : null,
          control: !follows
              ? null
              : SettingSwitch(
                  key: Key('$what switch'),
                  value: !following,
                  onChanged: now == null || following && now.followed == null
                      ? null
                      : (on) => _choose(now, on ? now.followed : null),
                ),
          below: following
              ? null
              : now == null
              ? (_models.reading ? const LoadingRow() : null)
              : ModelMenu(
                  providers: now.offered,
                  favorites: now.favorites,
                  choice: choice,
                  unset: standard == null ? 'None' : 'Choose model',
                  onChanged: (next) => _choose(now, next),
                  onFavorite: (model) => _star(now, model),
                ),
        ),
        if (_models.problem case final problem?)
          WarningNotice(problem, danger: true),
      ],
    );
  }
}
