import 'dart:async';

import 'package:flutter/material.dart';

import '../editing/line_field.dart' show inTextField;
import '../shortcuts/keymap.dart';
import 'workspace_state.dart';

class const UndoIntent() extends Intent;

class const RedoIntent() extends Intent;

class LiveFocusNode({super.debugLabel, super.onKeyEvent}) extends FocusNode;

class _HistoryAction<T extends Intent>(
  final Future<void> Function() run,
  final bool Function() active,
) extends Action<T> {
  @override
  bool isEnabled(T intent) {
    if (!active()) return false;
    final focus = primaryFocus;
    return !inTextField(focus?.context) || focus is LiveFocusNode;
  }

  @override
  Object? invoke(T intent) {
    unawaited(run());
    return null;
  }
}

class const UndoScope({
  super.key,
  required final WorkspaceState? state,
  required final bool Function() active,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final state = this.state;
    if (state == null) return child;
    bool paged() => active() && state.open.value != null;
    return Shortcuts(
      shortcuts: {
        withLead(.keyZ): const UndoIntent(),
        withLead(.keyZ, shift: true): const RedoIntent(),
        if (controlLeads) withLead(.keyY): const RedoIntent(),
      },
      child: Actions(
        actions: {
          UndoIntent: _HistoryAction<UndoIntent>(state.undo, paged),
          RedoIntent: _HistoryAction<RedoIntent>(state.redo, paged),
        },
        child: child,
      ),
    );
  }
}
