import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_engine.dart';
import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_address_text.dart';
import 'browser_page_cards.dart';

const _widest = 420.0;
const _lowest = 200.0;
const _silenceLabel = 'Don’t let this page ask again';

class const BrowserDialogCard({super.key, required final BrowserPage page})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => switch (page.dialog) {
    null => const SizedBox.shrink(),
    final dialog => ColoredBox(
      color: context.ws.scrim,
      child: LayoutBuilder(
        builder: (context, box) => SingleChildScrollView(
          padding: const .all(WsMetrics.space3),
          child: Align(
            alignment: .topCenter,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: _widest,
                maxHeight: math.max(
                  _lowest,
                  box.maxHeight - 2 * WsMetrics.space3,
                ),
              ),
              child: _Card(key: ObjectKey(dialog), page: page, dialog: dialog),
            ),
          ),
        ),
      ),
    ),
  };
}

class const _Card({
  super.key,
  required final BrowserPage page,
  required final BrowserDialog dialog,
}) extends StatefulWidget {
  @override
  State<_Card> createState() => _CardState();
}

class _CardState() extends State<_Card> {
  final _focus = FocusNode(debugLabel: 'page dialog');
  final _field = FocusNode(debugLabel: 'page dialog answer');
  late final _text = TextEditingController(text: widget.dialog.filled);

  BrowserDialog get _dialog => widget.dialog;

  bool get _asksText => _dialog.kind == .prompt;

  @override
  void initState() {
    super.initState();
    _text.addListener(() => _dialog.filled = _text.text);
    if (!_dialog.focused) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (!_asksText) return _focus.requestFocus();
      _field.requestFocus();
      _text.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _text.text.length,
      );
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    _field.dispose();
    _text.dispose();
    super.dispose();
  }

  void _answer({required bool accept}) {
    final focused = _focus.hasFocus;
    _dialog.answer(accept: accept);
    if (focused) unawaited(widget.page.focus());
  }

  void _silence(bool on) => setState(() => _dialog.silence = on);

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return .ignored;
    switch (event.logicalKey) {
      case .escape:
        _answer(accept: false);
      case .enter || .numpadEnter
          when node.hasPrimaryFocus || _field.hasPrimaryFocus:
        _answer(accept: _dialog.kind != .unencrypted);
      default:
        return .ignored;
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final (yes, no) = switch (_dialog.kind) {
      .alert => ('OK', null),
      .leave => ('Leave', 'Stay'),
      .unencrypted => ('Cancel', _dialog.action),
      _ => ('OK', 'Cancel'),
    };
    final accepts = _dialog.kind != .unencrypted;
    return Focus(
      focusNode: _focus,
      onKeyEvent: _key,
      child: PageCard(
        label: 'Dialog of ${_dialog.host}',
        title: BrowserAddressText(
          _dialog.title ?? _dialog.host,
          style: TextStyle(
            color: context.ws.text,
            fontWeight: WsMetrics.fwSemibold,
          ),
        ),
        text: _dialog.text,
        body: [
          if (_asksText)
            TextField(
              key: const Key('page dialog answer'),
              controller: _text,
              focusNode: _field,
            ),
          if (_dialog.again)
            MergeSemantics(
              child: GestureDetector(
                behavior: .opaque,
                excludeFromSemantics: true,
                onTap: () => _silence(!_dialog.silence),
                child: Row(
                  spacing: WsMetrics.space2,
                  children: [
                    Checkbox(
                      value: _dialog.silence,
                      materialTapTargetSize: .shrinkWrap,
                      visualDensity: const VisualDensity(
                        horizontal: VisualDensity.minimumDensity,
                        vertical: VisualDensity.minimumDensity,
                      ),
                      onChanged: (on) => _silence(on ?? false),
                    ),
                    const Expanded(child: Text(_silenceLabel)),
                  ],
                ),
              ),
            ),
        ],
        actions: [
          if (no != null)
            SecondaryButton(
              label: no,
              focusable: true,
              onPressed: () => _answer(accept: !accepts),
            ),
          PrimaryButton(
            label: yes,
            focusable: true,
            onPressed: () => _answer(accept: accepts),
          ),
        ],
      ),
    );
  }
}
