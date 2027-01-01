import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../owns.dart';
import '../rust/api/database.dart';
import 'pending_values.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'workspace_state.dart';

Widget unsavedMarked(
  WorkspaceState state,
  String table,
  String row,
  BridgeField field,
  Widget child,
) => switch (state.pendingValues.refusal(table, row, field.id)) {
  final why? => UnsavedValue(
    state: state,
    why: why,
    retry: why.canRetry(field),
    onDiscard: () =>
        state.pendingValues.discard((table: table, row: row), field.id),
    child: child,
  ),
  null => child,
};

class const UnsavedValue({
  super.key,
  required final WorkspaceState state,
  required final CellRefusal why,
  required final VoidCallback onDiscard,
  required final bool retry,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<UnsavedValue> createState() => _UnsavedValueState();
}

class _UnsavedValueState() extends State<UnsavedValue> with Owns {
  late final _teller = widget.state.pendingValues.teller;

  @override
  void initState() {
    super.initState();
    _claim();
    listen(_teller, () => setState(_claim));
  }

  void _claim() => _teller.value ??= this;

  @override
  void dispose() {
    if (_teller.value == this) scheduleMicrotask(() => _teller.value = null);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final marked = Stack(
      fit: .passthrough,
      clipBehavior: .none,
      children: [
        widget.child,
        Positioned(
          left: -WsMetrics.space2,
          right: -WsMetrics.space2,
          top: 0,
          bottom: 1,
          child: IgnorePointer(
            child: DecoratedBox(
              decoration: roundedBox(null, border: ws.danger),
            ),
          ),
        ),
      ],
    );
    if (_teller.value != this) return marked;
    return AnchoredMenu(
      height: 200,
      width: 320,
      menu: (_) => FloatingPanel(
        key: const Key('unsaved value'),
        constraints: const BoxConstraints(maxHeight: 200),
        width: 320,
        padding: const .all(WsMetrics.space3),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          spacing: WsMetrics.space3,
          children: [
            Flexible(
              child: SingleChildScrollView(
                primary: false,
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Told(
                      'Not saved: ${widget.why.message}',
                      child: Text(
                        'Not saved: ${widget.why.message}',
                        style: compactStyle(ws.danger),
                      ),
                    ),
                    if (widget.why.typed case final text?
                        when !widget.retry && text.isNotEmpty)
                      SelectableText(text),
                  ],
                ),
              ),
            ),
            Wrap(
              spacing: WsMetrics.space2,
              children: [
                if (widget.retry)
                  SecondaryButton(
                    label: 'Try again',
                    onPressed: () => unawaited(
                      widget.state.pendingValues.tryAgain(widget.why),
                    ),
                  ),
                GhostButton(
                  label: 'Discard change',
                  onPressed: widget.onDiscard,
                ),
              ],
            ),
          ],
        ),
      ),
      child: marked,
    );
  }
}
