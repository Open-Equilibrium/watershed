import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../session/pasted_keys.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/paste.dart' show isPlainPaste;
import 'citation_text.dart';

const _shortestKey = 32;

class PromptFormatter extends TextInputFormatter {
  PromptFormatter({required this.onKeys, required this.fillSecret});

  final ValueChanged<List<PastedKey>> onKeys;
  final bool Function(String value) fillSecret;
  late final actions = <Type, Action<Intent>>{
    UndoTextIntent: _Restores<UndoTextIntent>(this),
    RedoTextIntent: _Restores<RedoTextIntent>(this),
    PasteTextIntent: CallbackAction<PasteTextIntent>(
      onInvoke: (intent) => _paste(_editor, intent.cause),
    ),
  };
  var _plain = false;
  var _restoring = false;

  bool pastesPlain(KeyEvent event) {
    if (!isPlainPaste(event)) return false;
    if (event is KeyDownEvent) unawaited(_pastePlain());
    return true;
  }

  Widget menu(BuildContext _, EditableTextState editor) =>
      AdaptiveTextSelectionToolbar.buttonItems(
        anchors: editor.contextMenuAnchors,
        buttonItems: [
          for (final item in editor.contextMenuButtonItems)
            item.type == ContextMenuButtonType.paste
                ? item.copyWith(
                    onPressed: () => unawaited(
                      _paste(editor, SelectionChangedCause.toolbar),
                    ),
                  )
                : item,
        ],
      );

  bool get plain => _plain;

  static EditableTextState? get _editor =>
      primaryFocus?.context?.findAncestorStateOfType<EditableTextState>();

  Future<void> _paste(
    EditableTextState? editor,
    SelectionChangedCause cause,
  ) async {
    if (editor == null || !editor.pasteEnabled) return;
    final copied = await Clipboard.getData(Clipboard.kTextPlain);
    if (copied?.text == null || !editor.mounted) return;
    final kept = withoutKeys(copied!.text!);
    final value = editor.textEditingValue;
    final TextSelection(:start, :end, :isValid) = value.selection;
    if (cause == SelectionChangedCause.toolbar) editor.hideToolbar();
    if (kept == null || !isValid) return;
    editor.userUpdateTextEditingValue(
      TextEditingValue(
        text: value.text.replaceRange(start, end, kept),
        selection: TextSelection.collapsed(offset: start + kept.length),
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
    return withWholeTokens(
      oldValue,
      kept == entered
          ? newValue
          : TextEditingValue(
              text: newValue.text.replaceRange(range.start, range.end, kept),
              selection: TextSelection.collapsed(
                offset: range.start + kept.length,
              ),
            ),
    );
  }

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

class _Restores<T extends Intent> extends Action<T> {
  _Restores(this.formatter);

  final PromptFormatter formatter;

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

class KeyPastes extends StatelessWidget {
  const KeyPastes({super.key, required this.keys, required this.child});

  final PromptFormatter keys;
  final Widget child;

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) => keys.pastesPlain(event)
        ? KeyEventResult.handled
        : KeyEventResult.ignored,
    child: Actions(actions: keys.actions, child: child),
  );
}

const keyLeftOut =
    'Liquid left out a pasted key. To give an agent a key, paste it into a '
    'thread’s message.';

class WithoutKeys extends StatefulWidget {
  const WithoutKeys({super.key, this.onLeftOut, required this.builder});

  final VoidCallback? onLeftOut;
  final Widget Function(PromptFormatter keys) builder;

  @override
  State<WithoutKeys> createState() => _WithoutKeysState();
}

class _WithoutKeysState extends State<WithoutKeys> {
  late final _keys = PromptFormatter(
    onKeys: (_) => switch (widget.onLeftOut) {
      final told? => told(),
      null => setState(() => _leftOut = true),
    },
    fillSecret: (_) => false,
  );
  var _leftOut = false;

  @override
  Widget build(BuildContext context) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: WsMetrics.space2,
    children: [
      KeyPastes(keys: _keys, child: widget.builder(_keys)),
      if (_leftOut)
        Semantics(
          liveRegion: true,
          child: Text(keyLeftOut, style: smallStyle(context.ws.warning)),
        ),
    ],
  );
}
