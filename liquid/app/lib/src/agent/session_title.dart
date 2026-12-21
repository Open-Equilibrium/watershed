import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../text.dart';
import '../session/session_state.dart';

class SessionTitle extends StatefulWidget {
  const SessionTitle({super.key, required this.state, this.style});

  final SessionState state;
  final TextStyle? style;

  @override
  State<SessionTitle> createState() => _SessionTitleState();
}

class _SessionTitleState extends State<SessionTitle> {
  final _field = TextEditingController();
  var _renaming = false;

  @override
  void initState() {
    super.initState();
    widget.state.thread.renaming.addListener(_renameRequested);
  }

  @override
  void dispose() {
    widget.state.thread.renaming.removeListener(_renameRequested);
    _field.dispose();
    super.dispose();
  }

  void _renameRequested() {
    if (!widget.state.thread.renaming.value) return;
    widget.state.thread.renaming.value = false;
    _begin();
  }

  void _begin() {
    final title = widget.state.thread.sessionTitle.value ?? '';
    writeText(_field, textAtEnd(title));
    setState(() => _renaming = true);
  }

  void _save() {
    final title = _field.text.trim();
    setState(() => _renaming = false);
    if (title.isNotEmpty && title != widget.state.thread.sessionTitle.value) {
      unawaited(widget.state.thread.renameSession(title));
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_renaming) {
      return CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): () =>
              setState(() => _renaming = false),
        },
        child: TextField(
          key: const Key('rename field'),
          controller: _field,
          autofocus: true,
          style: widget.style,
          decoration: const InputDecoration.collapsed(hintText: 'Thread name'),
          onSubmitted: (_) => _save(),
        ),
      );
    }
    return GestureDetector(
      key: const Key('session title'),
      behavior: HitTestBehavior.opaque,
      onDoubleTap: widget.state.thread.session == null ? null : _begin,
      child: ValueListenableBuilder(
        valueListenable: widget.state.thread.sessionTitle,
        builder: (context, title, _) => Text(
          title ?? 'New thread',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: widget.style,
        ),
      ),
    );
  }
}
