import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../pasted_keys/key_pastes.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'failures.dart';

typedef PullRequestTexts = ({
  TextEditingController comment,
  RemoteEdit title,
  RemoteEdit description,
});

class RemoteEdit() extends ChangeNotifier {
  final text = TextEditingController();
  ({String from, String to})? _saved;
  bool _editing = false;
  bool _saving = false;
  bool _closed = false;

  bool get editing => _editing;
  bool get saving => _saving;
  bool get open => _editing || _saving;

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

  Future<void> save(RemoteText shown) async {
    if (_saving) return;
    final typed = shown.multiline ? text.text : text.text.trim();
    if ((!shown.multiline && typed.isEmpty) || typed == _latest(shown.text)) {
      return cancel();
    }
    _show(editing: false, saving: true);
    final saved = await shown.state.reported(shown.failure, () async {
      try {
        await shown.write(typed);
      } on Object catch (error) {
        if (_closed) throw Exception('$error Your text was: $typed');
        rethrow;
      }
    });
    if (!saved) return _show(editing: true);
    _saved = (from: shown.text, to: typed);
    try {
      await shown.onSaved?.call();
    } finally {
      _show(editing: false);
    }
  }
}

class const RemoteText({
  super.key,
  required final SessionState state,
  required final RemoteEdit edit,
  required final String text,
  required final bool canEdit,
  required final Widget shown,
  required final String fieldLabel,
  required final String failure,
  required final Future<void> Function(String text) write,
  final Future<void> Function()? onSaved,
  final bool multiline = false,
}) extends StatelessWidget {
  void _save() => unawaited(edit.save(this));

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: edit,
    builder: (context, _) => edit.editing ? _field(context) : _reading(context),
  );

  Widget _field(BuildContext context) {
    final field = CallbackShortcuts(
      bindings: {
        const Keys(.escape).activator: edit.cancel,
        withLead(.enter): _save,
      },
      child: Semantics(
        label: fieldLabel,
        child: WithoutKeys(
          builder: (keys) => TextField(
            key: Key(fieldLabel),
            controller: edit.text,
            autofocus: true,
            minLines: multiline ? 3 : 1,
            maxLines: multiline ? 12 : 1,
            inputFormatters: [keys],
            contextMenuBuilder: keys.menu,
            style: compactStyle(context.ws.text),
            onSubmitted: multiline ? null : (_) => _save(),
            decoration: const InputDecoration(isDense: true),
          ),
        ),
      ),
    );
    final buttons = [
      GhostButton(label: 'Cancel', onPressed: edit.cancel),
      PrimaryButton(label: 'Save', onPressed: _save),
    ];
    return multiline
        ? Column(
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space2,
            children: [
              field,
              Row(
                mainAxisAlignment: .end,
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
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          shown,
          if (edit.saving)
            saving
          else if (canEdit)
            Align(
              alignment: .centerLeft,
              child: GhostButton(
                label: 'Edit description',
                onPressed: () => edit.begin(text),
              ),
            ),
        ],
      );
    }
    return Row(
      crossAxisAlignment: .start,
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
