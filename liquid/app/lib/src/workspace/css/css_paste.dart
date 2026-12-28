import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../shortcuts/paste_keys.dart';
import 'css_box.dart';
import 'css_events.dart';
import 'css_input.dart';
import 'css_kinds.dart';
import 'css_limits.dart';

const _on = 'onPaste';

Future<void> _heard(CssInput input, Box box, VoidCallback usual) async {
  final copied = await Clipboard.getData(Clipboard.kTextPlain);
  final text = copied?.text ?? '';
  final events = input.events;
  if (text.isEmpty || text.length > maxPastedText) return usual();
  events.send([
    CssStep(_on, input.now(box), value: {...input.marks(box), 'text': text}),
  ], then: ({required refused}) => refused ? null : usual());
}

bool pastes(CssInput input, Box box, KeyEvent event) {
  if (event is! KeyDownEvent || box.isField || !isPaste(event)) return false;
  if (!input.events.hears(box, _on)) return false;
  unawaited(_heard(input, box, () {}));
  return true;
}

final class CssPaste(final CssInput input, final Box Function() field) {
  late final actions = <Type, Action<Intent>>{PasteTextIntent: _Pastes(this)};

  bool get heard => input.events.hears(field(), _on);

  Future<void> paste(EditableTextState editor, SelectionChangedCause cause) {
    void usual() {
      if (!editor.mounted) return;
      final pasted = editor.pasteText(cause);
      unawaited(pasted.catchError((_) {}, test: (_) => !editor.mounted));
    }

    if (heard && !editor.widget.readOnly) return _heard(input, field(), usual);
    usual();
    return Future.value();
  }

  Widget menu(BuildContext _, EditableTextState editor) =>
      AdaptiveTextSelectionToolbar.buttonItems(
        anchors: editor.contextMenuAnchors,
        buttonItems: [
          for (final item in editor.contextMenuButtonItems)
            item.type == .paste
                ? item.copyWith(
                    onPressed: () {
                      editor.hideToolbar();
                      unawaited(paste(editor, .toolbar));
                    },
                  )
                : item,
        ],
      );
}

final class _Pastes(final CssPaste _paste) extends Action<PasteTextIntent> {
  @override
  Object? invoke(PasteTextIntent intent) {
    final editor = primaryFocus?.context
        ?.findAncestorStateOfType<EditableTextState>();
    return editor == null
        ? callingAction?.invoke(intent)
        : _paste.paste(editor, intent.cause);
  }
}
