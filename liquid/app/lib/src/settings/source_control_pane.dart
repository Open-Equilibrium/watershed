import 'dart:async';

import 'package:flutter/material.dart';

import '../agent/start_page.dart';
import '../controls.dart';
import '../rust/api/session.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import '../theme/tokens.g.dart';
import 'host_settings_pane.dart';

/// T3 Code's Source control & issues page, its Commits & pull requests section: how commit and pull
/// request text is written, and the model that writes it (T3's source control writer model).
class SourceControlPane extends StatelessWidget {
  const SourceControlPane({super.key, required this.host});

  final HostBackend host;

  @override
  Widget build(BuildContext context) => HostSettingsPane(
    host: host,
    title: 'Source control & issues',
    builder: (context, settings, save) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SettingsSectionTitle('Commits & pull requests'),
        SettingRow(
          title: 'Commit and pull request writing',
          description: _writingDescription(settings.writingMode),
          reset: settings.writingMode == BridgeWritingMode.repoConventions
              ? null
              : SettingResetIcon(
                  label: 'Reset commit and pull request writing to default',
                  onPressed: () => save(
                    const BridgeHostSettingsPatch(
                      writingMode: BridgeWritingMode.repoConventions,
                      settleAfterOff: false,
                    ),
                  ),
                ),
          below: Segments<BridgeWritingMode>(
            options: const [
              (BridgeWritingMode.repoConventions, 'Repository conventions'),
              (BridgeWritingMode.conventionalCommits, 'Conventional Commits'),
              (BridgeWritingMode.custom, 'Custom instructions'),
            ],
            selected: settings.writingMode,
            dense: true,
            onSelect: (mode) => save(
              BridgeHostSettingsPatch(writingMode: mode, settleAfterOff: false),
            ),
          ),
        ),
        if (settings.writingMode == BridgeWritingMode.custom)
          Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space5),
            child: _InstructionsField(
              value: settings.customInstructions,
              onCommit: (text) => save(
                BridgeHostSettingsPatch(
                  customInstructions: text,
                  settleAfterOff: false,
                ),
              ),
            ),
          ),
        SettingRow.text(
          followPullRequestTemplatesText,
          control: SettingSwitch(
            key: const Key('follow-templates'),
            resetLabel: 'Reset pull request templates to default',
            onReset: settings.followTemplates
                ? null
                : () => save(
                    const BridgeHostSettingsPatch(
                      followTemplates: true,
                      settleAfterOff: false,
                    ),
                  ),
            value: settings.followTemplates,
            onChanged: (on) => save(
              BridgeHostSettingsPatch(
                followTemplates: on,
                settleAfterOff: false,
              ),
            ),
          ),
        ),
        _WriterModelRow(host: host),
      ],
    ),
  );
}

String _writingDescription(BridgeWritingMode mode) => switch (mode) {
  BridgeWritingMode.repoConventions => "Commit messages and pull request titles and descriptions match each project's history.",
  BridgeWritingMode.conventionalCommits => 'Conventional Commit prefixes, with short pull request titles and descriptions.',
  BridgeWritingMode.custom => 'Your instructions shape commit messages and pull request titles and descriptions.',
};

/// The custom instructions, saved when the field loses focus, as T3 Code saves them.
class _InstructionsField extends StatefulWidget {
  const _InstructionsField({required this.value, required this.onCommit});

  final String value;
  final ValueChanged<String> onCommit;

  @override
  State<_InstructionsField> createState() => _InstructionsFieldState();
}

class _InstructionsFieldState extends State<_InstructionsField> {
  late final _text = TextEditingController(text: widget.value);
  final _focus = FocusNode();

  @override
  void initState() {
    super.initState();
    _focus.addListener(_saveOnBlur);
  }

  @override
  void dispose() {
    _focus
      ..removeListener(_saveOnBlur)
      ..dispose();
    _text.dispose();
    super.dispose();
  }

  void _saveOnBlur() {
    if (_focus.hasFocus) return;
    final text = _text.text.trim();
    if (text != widget.value) widget.onCommit(text);
  }

  @override
  Widget build(BuildContext context) => TextField(
    key: const Key('source-control-instructions'),
    controller: _text,
    focusNode: _focus,
    minLines: 3,
    maxLines: 6,
    decoration: const InputDecoration(
      hintText: 'Keep commit subjects under 60 characters. Keep pull request descriptions short and plain.',
    ),
  );
}

/// The source control writer model, saved to T3 Code. Switched off, the text generation model writes
/// commit and pull request text; switched on, this model does.
class _WriterModelRow extends StatefulWidget {
  const _WriterModelRow({required this.host});

  final HostBackend host;

  @override
  State<_WriterModelRow> createState() => _WriterModelRowState();
}

class _WriterModelRowState extends State<_WriterModelRow> {
  List<BridgeProvider>? _providers;
  List<BridgeModelFavorite> _favorites = const [];
  BridgeModelChoice? _writer;
  BridgeModelChoice? _textGeneration;
  String? _problem;
  Future<void> _saves = Future.value();

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    try {
      final providers = await widget.host.providers();
      final writer = await widget.host.sourceControlWriterModel();
      final textGeneration = await widget.host.textGenerationModel();
      final favorites = await widget.host.favorites();
      if (!mounted) return;
      setState(() {
        _providers = providers;
        _writer = writer;
        _textGeneration = textGeneration;
        _favorites = favorites;
      });
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _problem =
              'Could not read the source control writer model: $error',
        );
      }
    }
  }

  Future<void> _set(BridgeModelChoice? next) async {
    setState(() {
      _writer = next;
      _problem = null;
    });
    final save = _saves.then(
      (_) => widget.host.setSourceControlWriterModel(next),
    );
    _saves = save.catchError((_) {});
    try {
      await save;
    } on Object catch (error) {
      if (mounted) {
        setState(
          () => _problem =
              'Could not save the source control writer model: $error',
        );
      }
    }
  }

  Future<void> _star(BridgeModelFavorite model) async {
    final next = toggleModelFavorite(_favorites, model);
    setState(() => _favorites = next);
    try {
      await widget.host.setFavorites(next);
    } on Object catch (error) {
      if (mounted) {
        setState(() => _problem = 'Could not save the favorite models: $error');
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final providers = _providers;
    final writer = _writer;
    final textGeneration = _textGeneration;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        SettingRow.text(
          sourceControlWriterModelText,
          control: SettingSwitch(
            key: const Key('source-control-writer-switch'),
            value: writer != null,
            onChanged: textGeneration == null && writer == null
                ? null
                : (on) => unawaited(_set(on ? textGeneration : null)),
          ),
        ),
        if (providers != null && writer != null)
          Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space5),
            child: ModelMenu(
              providers: providers,
              favorites: _favorites,
              choice: writer,
              onChanged: (next) => unawaited(_set(next)),
              onFavorite: (model) => unawaited(_star(model)),
            ),
          ),
        if (_problem case final problem?) WarningNotice(problem, danger: true),
      ],
    );
  }
}

const followPullRequestTemplatesText = SettingText(
  'Follow pull request templates',
  'Use the repository’s pull request template when it has one.',
);

const sourceControlWriterModelText = SettingText(
  'Source control writer model',
  'Model for commit messages, pull request text, and branch or bookmark names. When disabled, use the text generation model.',
);

/// The settings of this page that the Settings search finds.
const sourceControlTexts = [
  followPullRequestTemplatesText,
  sourceControlWriterModelText,
];
