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
import 'pending_values.dart';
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
    typed: why.showStored || !why.canRetry(field) ? why.text : null,
    retry: why.canRetry(field)
        ? () => unawaited(state.pendingValues.tryAgain(why))
        : null,
    draft: why,
    child: child,
  ),
  null => child,
};

Widget unsavedDraft(
  WorkspaceState state,
  String table,
  List<BridgeField>? fields,
  UnsentText? inline,
) => ListenableBuilder(
  listenable: state.pendingValues,
  builder: (context, _) {
    for (final draft in state.pendingValues.refused) {
      if (draft == inline ||
          draft.place.owner != table ||
          draft.place.view != null) {
        continue;
      }
      var message = draft.refusal!;
      if (draft is CellRefusal && !draft.gone) {
        if (fields == null || fields.byId(draft.field) != null) continue;
        message = 'The field is gone.';
      }
      return UnsavedValue(
        state: state,
        draft: draft,
        message: message,
        retry: draft.retry,
        child: SelectableText(draft.text, style: compactStyle(context.ws.text)),
      );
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
  required final UnsentText draft,
  final VoidCallback? onDiscard,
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
                  onPressed: () {
                    widget.state.pendingValues.discardDraft(widget.draft);
                    widget.onDiscard?.call();
                  },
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
