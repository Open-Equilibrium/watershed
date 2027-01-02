import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'comment_draft.dart';
import 'controls.dart';
import 'spelling/spelling.dart';
import 'pasted_keys/key_pastes.dart';
import 'shortcuts/keymap.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class const CommentField({
  super.key,
  final Key? fieldKey,
  final TextEditingController? text,
  final String initial = '',
  final (Map<Object, CommentDraft> drafts, Object name)? draft,
  required final String hint,
  final String? label,
  required final String send,
  required final FutureOr<bool> Function(String text) onSend,
  final bool Function(String text)? canSend,
  final bool keepOnCancel = false,
  final bool sendsEmpty = false,
  final bool lockedWhileSending = false,
  final VoidCallback? onCancel,
  final FocusNode? focusNode,
  final bool autofocus = false,
  final int minLines = 1,
  final int maxLines = 4,
  final int? maxLength,
  final TextStyle? style,
  final InputDecoration? decoration,
  final List<Widget> extras = const [],
  final Widget Function(TextEditingController text, Widget field, Widget send)?
  layout,
}) extends StatefulWidget {
  @override
  State<CommentField> createState() => _CommentFieldState();
}

class _CommentFieldState() extends State<CommentField> {
  late final _target = widget.draft;
  late final _draft = switch (_target) {
    (final drafts, final name) => drafts[name] ?? CommentDraft(widget.initial),
    null => null,
  };
  late final _own = TextEditingController(text: _draft?.text ?? widget.initial);
  late final _text = widget.text ?? _own;
  var _busy = false;

  String get _said => _text.text.trim();

  @override
  void initState() {
    super.initState();
    _text.addListener(_typed);
    _draft?.addListener(_changed);
  }

  @override
  void dispose() {
    _draft?.removeListener(_changed);
    _text.removeListener(_typed);
    _own.dispose();
    super.dispose();
  }

  void _changed() {
    final text = _draft!.text;
    if (_text.text != text) _text.text = text;
  }

  void _typed() {
    setState(() {});
    if (_target case (final drafts, final name)) {
      final draft = _draft!;
      if (_text.text == draft.text) return;
      if (_text.text.isEmpty || _text.text == widget.initial) {
        _drop(_text.text);
      } else {
        draft.keep(drafts, name);
        draft.write(_text.text);
      }
    }
  }

  void _drop([String? cleared]) {
    if (_target case (final drafts, final name)) {
      final draft = _draft!;
      final next = draft.drop(drafts, name) ?? cleared;
      if (next != null) draft.write(next);
    }
  }

  bool get _ready =>
      (_said.isNotEmpty || widget.sendsEmpty) &&
      (widget.canSend?.call(_said) ?? true);

  Future<void> _send() async {
    final said = _said;
    if (_busy || !_ready) return;
    setState(() => _busy = true);
    final draft = _draft;
    final revision = draft?.revision;
    final sent = await widget.onSend(said);
    if (sent && draft != null && draft.revision == revision) {
      _drop('');
    }
    if (!mounted) return;
    setState(() => _busy = false);
    if (sent && draft == null && _said == said) _text.clear();
  }

  void _cancel() {
    if (!_text.value.composing.isCollapsed) {
      _text.clearComposing();
      return;
    }
    if (!widget.keepOnCancel) _drop();
    widget.onCancel!();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final locked = _busy && widget.lockedWhileSending;
    final onPressed = locked || !_ready ? null : _send;
    final button = widget.lockedWhileSending
        ? SendButton(
            label: widget.send,
            busy: _busy,
            onPressed: onPressed,
            disabledReason: _busy ? 'Sending' : 'Write something first',
          )
        : PrimaryButton(
            label: widget.send,
            onPressed: onPressed,
            disabledReason: 'Write something first',
          );
    final field = WithoutKeys(
      builder: (keys) => Spelling(
        text: _text,
        focus: widget.focusNode,
        keys: keys,
        builder: (spelling) => TextField(
          spellCheckConfiguration: locked ? null : spelling.configuration,
          key: widget.fieldKey,
          controller: _text,
          focusNode: spelling.focus,
          autofocus: widget.autofocus,
          readOnly: locked,
          inputFormatters: [
            keys,
            if (widget.maxLength case final length?)
              LengthLimitingTextInputFormatter(length),
          ],
          contextMenuBuilder: locked ? keys.menu : spelling.toolbar,
          minLines: widget.minLines,
          maxLines: widget.maxLines,
          style: widget.style ?? compactStyle(ws.text),
          decoration:
              (widget.decoration ??
                      .collapsed(
                        hintText: null,
                        hintStyle: TextStyle(color: ws.textMuted),
                      ))
                  .copyWith(hintText: widget.hint),
        ),
      ),
    );
    final named = widget.label == null
        ? field
        : Semantics(label: widget.label, textField: true, child: field);
    return CallbackShortcuts(
      bindings: {
        withLead(.enter): _send,
        const SingleActivator(.enter, control: true): _send,
        if (widget.onCancel != null) const SingleActivator(.escape): _cancel,
      },
      child: switch (widget.layout) {
        final layout? => layout(_text, named, button),
        null => Column(
          crossAxisAlignment: .stretch,
          spacing: WsMetrics.space2,
          children: [
            named,
            Wrap(
              alignment: .end,
              crossAxisAlignment: .center,
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              children: [
                ...widget.extras,
                if (widget.onCancel != null)
                  GhostButton(label: 'Cancel', onPressed: _cancel),
                button,
              ],
            ),
          ],
        ),
      },
    );
  }
}
