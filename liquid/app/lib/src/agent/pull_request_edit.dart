import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'failures.dart';

class PullRequestEdit extends ChangeNotifier {
  final text = TextEditingController();
  ({String from, String to})? _saved;
  bool _editing = false;
  bool _saving = false;
  bool _closed = false;

  bool get editing => _editing;
  bool get saving => _saving;

  @override
  void dispose() {
    _closed = true;
    text.dispose();
    super.dispose();
  }

  String _latest(String shown) => switch (_saved) {
    (:final from, :final to) when from == shown => to,
    _ => shown,
  };

  void begin(String shown) {
    text.text = _latest(shown);
    _show(editing: true);
  }

  void cancel() => _show(editing: false);

  void _show({required bool editing, bool saving = false}) {
    _editing = editing;
    _saving = saving;
    if (!_closed) notifyListeners();
  }

  Future<void> save(PullRequestText shown) async {
    if (_saving) return;
    final typed = shown.multiline ? text.text : text.text.trim();
    if ((!shown.multiline && typed.isEmpty) || typed == _latest(shown.text)) {
      return cancel();
    }
    _show(editing: false, saving: true);
    final saved = await shown.state.reported(
      shown.failure,
      () => shown.write(typed),
    );
    if (!saved) return _show(editing: true);
    _saved = (from: shown.text, to: typed);
    try {
      await shown.onSaved();
    } finally {
      _show(editing: false);
    }
  }
}

class PullRequestText extends StatelessWidget {
  const PullRequestText({
    super.key,
    required this.state,
    required this.edit,
    required this.text,
    required this.canEdit,
    required this.shown,
    required this.fieldLabel,
    required this.failure,
    required this.write,
    required this.onSaved,
    this.multiline = false,
  });

  final SessionState state;
  final PullRequestEdit edit;
  final String text;
  final bool canEdit;
  final Widget shown;
  final String fieldLabel;
  final String failure;
  final bool multiline;
  final Future<void> Function(String text) write;
  final Future<void> Function() onSaved;

  void _save() => unawaited(edit.save(this));

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: edit,
    builder: (context, _) => edit.editing ? _field(context) : _reading(context),
  );

  Widget _field(BuildContext context) {
    final field = CallbackShortcuts(
      bindings: {
        const Keys(LogicalKeyboardKey.escape).activator: edit.cancel,
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): _save,
      },
      child: Semantics(
        label: fieldLabel,
        child: TextField(
          key: Key(fieldLabel),
          controller: edit.text,
          autofocus: true,
          minLines: multiline ? 3 : 1,
          maxLines: multiline ? 12 : 1,
          style: compactStyle(context.ws.text),
          onSubmitted: multiline ? null : (_) => _save(),
          decoration: const InputDecoration(isDense: true),
        ),
      ),
    );
    final buttons = [
      GhostButton(label: 'Cancel', onPressed: edit.cancel),
      PrimaryButton(label: 'Save', onPressed: _save),
    ];
    return multiline
        ? Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: WsMetrics.space2,
            children: [
              field,
              Row(
                mainAxisAlignment: MainAxisAlignment.end,
                spacing: WsMetrics.space2,
                children: buttons,
              ),
            ],
          )
        : Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(child: field),
              ...buttons,
            ],
          );
  }

  Widget _reading(BuildContext context) {
    final saving = Text('Saving...', style: smallStyle(context.ws.textMuted));
    if (multiline) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space2,
        children: [
          shown,
          if (edit.saving)
            saving
          else if (canEdit)
            Align(
              alignment: Alignment.centerLeft,
              child: GhostButton(
                label: 'Edit description',
                onPressed: () => edit.begin(text),
              ),
            ),
        ],
      );
    }
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: WsMetrics.space1,
      children: [
        Flexible(child: shown),
        if (edit.saving)
          saving
        else if (canEdit)
          LiquidIconButton(
            icon: LucideIcons.pencil,
            tooltip: 'Edit title',
            onPressed: () => edit.begin(text),
          ),
      ],
    );
  }
}
