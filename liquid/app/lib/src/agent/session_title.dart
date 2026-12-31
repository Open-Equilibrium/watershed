import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../owns.dart';
import '../pasted_keys/key_pastes.dart';
import '../session/session_state.dart';
import '../workspace/tab_name.dart';

class const SessionTitle({
  super.key,
  required final SessionState state,
  final TextStyle? style,
}) extends StatefulWidget {
  @override
  State<SessionTitle> createState() => _SessionTitleState();
}

class _SessionTitleState() extends State<SessionTitle> with Owns {
  late final _thread = widget.state.thread;
  var _renaming = false;

  @override
  void initState() {
    super.initState();
    listen(_thread.renaming, _renameRequested);
  }

  void _renameRequested() {
    if (!_thread.renaming.value) return;
    _thread.renaming.value = false;
    _begin();
  }

  void _begin() => setState(() => _renaming = true);

  @override
  Widget build(BuildContext context) {
    if (_renaming) {
      return NameEditor(
        field: const Key('rename field'),
        name: _thread.sessionTitle.value ?? '',
        finishing: widget.state.finishing,
        onName: (title) => unawaited(_thread.renameSession(title)),
        onClose: ({required byKey}) => setState(() => _renaming = false),
        onLeftOut: () => widget.state.notify(.warning, keyLeftOut),
        hint: 'Thread name',
        style: widget.style,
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
