import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../listening.dart';
import '../opened_field.dart';
import '../pasted_keys/key_pastes.dart';
import '../session/session_state.dart';
import '../text.dart';

class const SessionTitle({
  super.key,
  required final SessionState state,
  final TextStyle? style,
}) extends StatefulWidget {
  @override
  State<SessionTitle> createState() => _SessionTitleState();
}

class _SessionTitleState()
    extends State<SessionTitle>
    with Listening<SessionTitle> {
  late final _thread = widget.state.thread;
  final _field = TextEditingController();
  var _renaming = false;

  @override
  void initState() {
    super.initState();
    listen(_thread.renaming, _renameRequested);
  }

  @override
  void dispose() {
    _field.dispose();
    super.dispose();
  }

  void _renameRequested() {
    if (!_thread.renaming.value) return;
    _thread.renaming.value = false;
    _begin();
  }

  void _begin() {
    letOpenedFieldFocus();
    final title = _thread.sessionTitle.value ?? '';
    writeText(_field, textAtEnd(title));
    setState(() => _renaming = true);
  }

  void _save() {
    final title = _field.text.trim();
    setState(() => _renaming = false);
    if (title.isNotEmpty && title != _thread.sessionTitle.value) {
      unawaited(_thread.renameSession(title));
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_renaming) {
      return CallbackShortcuts(
        bindings: {
          const SingleActivator(.escape): () =>
              setState(() => _renaming = false),
        },
        child: WithoutKeys(
          onLeftOut: () => widget.state.notify(.warning, keyLeftOut),
          builder: (keys) => TextField(
            key: const Key('rename field'),
            controller: _field,
            autofocus: true,
            style: widget.style,
            decoration: const .collapsed(hintText: 'Thread name'),
            onSubmitted: (_) => _save(),
            inputFormatters: [keys],
            contextMenuBuilder: keys.menu,
          ),
        ),
      );
    }
    return GestureDetector(
      key: const Key('session title'),
      behavior: .opaque,
      onDoubleTap: _thread.session == null ? null : _begin,
      child: ValueListenableBuilder(
        valueListenable: _thread.sessionTitle,
        builder: (context, title, _) =>
            OneLine(title ?? 'New thread', widget.style),
      ),
    );
  }
}
