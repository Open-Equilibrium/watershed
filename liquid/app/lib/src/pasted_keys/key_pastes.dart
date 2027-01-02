import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../editing/edited_span.dart';
import '../menu.dart';
import '../shortcuts/paste_keys.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'pasted_keys.dart';

const _shortestKey = 32;

class KeyFormatter({
  required final ValueChanged<List<PastedKey>> onKeys,
  required final bool Function(String value) fillSecret,
}) extends TextInputFormatter {
  late final actions = <Type, Action<Intent>>{
    UndoTextIntent: _Restores<UndoTextIntent>(this),
    RedoTextIntent: _Restores<RedoTextIntent>(this),
    PasteTextIntent: _Pastes(this),
  };
  var _plain = false;
  var _restoring = false;

  bool pastesPlain(KeyEvent event) {
    if (!isPlainPaste(event)) return false;
    if (event is KeyDownEvent) unawaited(_pastePlain());
    return true;
  }

  Widget menu(
    BuildContext _,
    EditableTextState editor, [
    List<ContextMenuButtonItem> extra = const [],
  ]) => inTapGroups(
    editor.context,
    AdaptiveTextSelectionToolbar.buttonItems(
      anchors: editor.contextMenuAnchors,
      buttonItems: [
        ...extra,
        for (final item in editor.contextMenuButtonItems)
          item.type == .paste
              ? item.copyWith(
                  onPressed: () => unawaited(_paste(editor, .toolbar)),
                )
              : item,
      ],
    ),
  );

  bool get plain => _plain;

  static EditableTextState? get _editor =>
      primaryFocus?.context?.findAncestorStateOfType<EditableTextState>();

  Future<void> _paste(
    EditableTextState editor,
    SelectionChangedCause cause,
  ) async {
    if (editor.widget.readOnly) return;
    final copied = await Clipboard.getData(Clipboard.kTextPlain);
    if (copied?.text == null || !editor.mounted) return;
    final kept = withoutKeys(copied!.text!);
    final value = editor.textEditingValue;
    final TextSelection(:start, :end, :isValid) = value.selection;
    if (cause == .toolbar) editor.hideToolbar();
    if (kept == null || !isValid) return;
    editor.userUpdateTextEditingValue(
      TextEditingValue(
        text: value.text.replaceRange(start, end, kept),
        selection: .collapsed(offset: start + kept.length),
      ),
      cause,
    );
  }

  Future<void> _pastePlain() async {
    const cause = SelectionChangedCause.keyboard;
    final context = primaryFocus?.context;
    if (context == null) return;
    final editor = _editor;
    _plain = true;
    try {
      if (editor != null) {
        await editor.pasteText(cause);
      } else if (Actions.invoke(context, const PasteTextIntent(cause))
          case final Future<void> pasted) {
        await pasted;
      }
    } finally {
      _plain = false;
    }
  }

  String? withoutKeys(String pasted) {
    final found = _plain || pasted.length < _shortestKey
        ? null
        : splitPastedKeys(pasted);
    if (found == null) return pasted;
    final (:keys, :text) = found;
    if (keys.length == 1 && text.isEmpty && fillSecret(keys.single.value)) {
      return null;
    }
    onKeys(keys);
    return text;
  }

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    if (_restoring) return newValue;
    final range = _entered(oldValue, newValue);
    final entered = range.textInside(newValue.text);
    final kept = withoutKeys(entered);
    if (kept == null) return oldValue;
    return settled(
      oldValue,
      kept == entered
          ? newValue
          : TextEditingValue(
              text: newValue.text.replaceRange(range.start, range.end, kept),
              selection: .collapsed(offset: range.start + kept.length),
            ),
    );
  }

  TextEditingValue settled(TextEditingValue before, TextEditingValue next) =>
      next;

  static TextRange _entered(TextEditingValue before, TextEditingValue next) {
    final range = insertedRange(before, next);
    final TextRange(:start, :end) = before.composing;
    final replaced = range.end - (next.text.length - before.text.length);
    return start < 0 || range.start < start || replaced > end
        ? range
        : TextRange(
            start: start,
            end: end + next.text.length - before.text.length,
          );
  }
}

class _Pastes(final KeyFormatter formatter) extends Action<PasteTextIntent> {
  @override
  Object? invoke(PasteTextIntent intent) => switch (KeyFormatter._editor) {
    final editor? => formatter._paste(editor, intent.cause),
    null => callingAction?.invoke(intent),
  };
}

class _Restores<T extends Intent>(final KeyFormatter formatter)
    extends Action<T> {
  @override
  Object? invoke(T intent) {
    formatter._restoring = true;
    try {
      callingAction?.invoke(intent);
    } finally {
      formatter._restoring = false;
    }
    return null;
  }
}

class const KeyPastes({
  super.key,
  required final KeyFormatter keys,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) => keys.pastesPlain(event) ? .handled : .ignored,
    child: Actions(actions: keys.actions, child: child),
  );
}

const keyLeftOut =
    'Liquid left out a pasted key. To give an agent a key, paste it into a '
    'thread’s message.';

class const WithoutKeys({
  super.key,
  final VoidCallback? onLeftOut,
  required final Widget Function(KeyFormatter keys) builder,
}) extends StatefulWidget {
  @override
  State<WithoutKeys> createState() => _WithoutKeysState();
}

class _WithoutKeysState() extends State<WithoutKeys> {
  late final _keys = KeyFormatter(
    onKeys: (_) => switch (widget.onLeftOut) {
      final told? => told(),
      null => setState(() => _leftOut = true),
    },
    fillSecret: (_) => false,
  );
  var _leftOut = false;

  @override
  Widget build(BuildContext context) {
    final field = KeyPastes(keys: _keys, child: widget.builder(_keys));
    if (widget.onLeftOut != null) return field;
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        field,
        if (_leftOut)
          Told(
            keyLeftOut,
            child: Text(keyLeftOut, style: smallStyle(context.ws.warning)),
          ),
      ],
    );
  }
}
