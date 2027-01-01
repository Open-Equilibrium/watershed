import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../owns.dart';
import '../rust/api/database.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'lookup.dart';
import 'workspace_state.dart';

Widget unsavedMarked(
  WorkspaceState state,
  String table,
  String row,
  BridgeField field,
  Widget child, {
  Object? group,
}) => switch (state.pendingValues.refusal(table, row, field.id)) {
  final why? => UnsavedValue(
    state: state,
    group: group,
    message: why.message,
    typed: why.canRetry(field) ? null : why.typed,
    retry: why.canRetry(field)
        ? () => unawaited(state.pendingValues.tryAgain(why))
        : null,
    onDiscard: () =>
        state.pendingValues.discard((table: table, row: row), field.id),
    child: child,
  ),
  null => child,
};

Widget unsavedDraft(
  WorkspaceState state,
  String table,
  List<BridgeField>? fields,
) => ListenableBuilder(
  listenable: state.pendingValues,
  builder: (context, _) {
    final pending = state.pendingValues;
    Widget warning(
      String text,
      String why,
      VoidCallback discard, [
      VoidCallback? retry,
    ]) => UnsavedValue(
      state: state,
      message: why,
      retry: retry,
      onDiscard: discard,
      child: SelectableText(text, style: compactStyle(context.ws.text)),
    );
    for (final draft in pending.drafts) {
      if (draft.place == table && draft.refusal != null) {
        return warning(
          draft.text,
          draft.refusal!,
          () => pending.discardDraft(draft),
          draft.retry,
        );
      }
    }
    for (final (at, id, why) in pending.refused) {
      if (at.table == table && fields != null && fields.byId(id) == null) {
        return warning(
          why.typed ?? '',
          'The field is gone.',
          () => pending.discard(at, id),
        );
      }
    }
    return const SizedBox.shrink();
  },
);

class const UnsavedValue({
  super.key,
  required final WorkspaceState state,
  required final String message,
  final String? typed,
  final Object? group,
  required final VoidCallback onDiscard,
  required final VoidCallback? retry,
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
      within: widget.group,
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
                      'Not saved: ${widget.message}',
                      child: Text(
                        'Not saved: ${widget.message}',
                        style: compactStyle(ws.danger),
                      ),
                    ),
                    if (widget.typed case final text? when text.isNotEmpty)
                      SelectableText(text),
                  ],
                ),
              ),
            ),
            Wrap(
              spacing: WsMetrics.space2,
              children: [
                if (widget.retry case final retry?)
                  SecondaryButton(label: 'Try again', onPressed: retry),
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
