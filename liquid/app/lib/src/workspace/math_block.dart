import 'history_dialog.dart' show LiveFocusNode;

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_math_fork/flutter_math.dart';

import '../text.dart';
import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'text_edit.dart';
import 'page_views.dart';
import 'focus_gate.dart';
import 'workspace_state.dart';

const mathSize = 20.0;

class MathBlock extends StatefulWidget {
  const MathBlock({super.key, required this.views, required this.view});

  final PageViews views;
  final BridgeView view;

  @override
  State<MathBlock> createState() => _MathBlockState();
}

class _MathBlockState extends State<MathBlock> implements CaretRect {
  final _text = TextEditingController();
  final _source = GlobalKey();
  late final _focus = LiveFocusNode(
    debugLabel: 'Math Block',
    onKeyEvent: (_, event) => _key(event),
  );
  String? _stored;
  bool _quiet = false;
  int _reads = 0;
  var _edits = EditChain();
  StreamSubscription<BridgeChange>? _followed;
  StreamSubscription<String>? _settled;

  WorkspaceState get _state => widget.views.state;
  String get _page => widget.views.page;
  String get _block => widget.view.block;
  bool _editing = false;

  @override
  void initState() {
    super.initState();
    _text.addListener(_typed);
    _focus.addListener(_left);
    widget.views.caret.addListener(_takeCaret);
    _followed = follow(
      _state.workspace,
      BridgeResource(
        kind: BridgeResourceKind.block,
        page: _page,
        block: _block,
      ),
    ).listen((_) => unawaited(_read()), onError: _report);
    _settled = widget.views.settled
        .where((settled) => settled == _block)
        .listen((_) => unawaited(_read()));
  }

  @override
  void dispose() {
    if (_stored != null && _text.text != _stored) _send(_text.text);
    widget.views.caret.removeListener(_takeCaret);
    unawaited(_followed?.cancel());
    unawaited(_settled?.cancel());
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _left() {
    if (_focus.hasFocus) return;
    if (_editing && mounted) setState(() => _editing = false);
  }

  @override
  Rect? caretRect() {
    final editable = _editable(_source.currentContext?.findRenderObject());
    if (editable == null || !editable.attached || !editable.hasSize) {
      return null;
    }
    final at = _text.selection.extentOffset.clamp(0, _text.text.length);
    final local = editable.getLocalRectForCaret(TextPosition(offset: at));
    return Rect.fromPoints(
      editable.localToGlobal(local.topLeft),
      editable.localToGlobal(local.bottomRight),
    );
  }

  static RenderEditable? _editable(RenderObject? node) {
    if (node is RenderEditable) return node;
    RenderEditable? found;
    node?.visitChildren((child) {
      found ??= _editable(child);
    });
    return found;
  }

  void _report(Object error) {
    if (mounted) _state.readFailed(error);
  }

  Future<void> _read() async {
    final read = ++_reads;
    final views = widget.views;
    final clean = views.pending(_block) == 0;
    final sent = views.sent(_block);
    final BridgeAnswer answer;
    try {
      answer = await _state.read(
        query(BridgeQueryKind.math, page: _page, block: _block),
      );
    } on Object catch (error) {
      _report(error);
      return;
    }
    final text = answer.text;
    if (!mounted || read != _reads || text == null) return;
    if (!clean || views.pending(_block) > 0 || sent != views.sent(_block)) {
      return;
    }
    final first = _stored == null;
    final stored = _stored;
    _stored = text;
    _edits = EditChain();
    if (stored != null && _composing) {
      final composing = _text.value.composing;
      final typed = _text.value.text.substring(composing.start, composing.end);
      final at = rebased(composing.start, stored, text);
      _quiet = true;
      writeText(
        _text,
        TextEditingValue(
          text: text.replaceRange(at, at, typed),
          selection: TextSelection.collapsed(offset: at + typed.length),
          composing: TextRange(start: at, end: at + typed.length),
        ),
      );
      _quiet = false;
    } else if (_text.text != text) {
      _quiet = true;
      writeText(
        _text,
        TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(
            offset: _text.selection.baseOffset.clamp(0, text.length),
          ),
        ),
      );
      _quiet = false;
    }
    setState(() {});
    if (first) _takeCaret();
  }

  bool get _composing => !_text.value.composing.isCollapsed;

  void _typed() {
    if (_quiet || _stored == null) return;
    setState(() {});
    if (_composing && !_state.quitting) return;
    _send(_text.text);
  }

  void _send(String text) {
    final stored = _stored!;
    if (_edits.refused != null) {
      unawaited(_read());
      return;
    }
    if (text == stored) return;
    _stored = text;
    unawaited(
      widget.views
          .write(textEdit(_page, _block, stored, text), [_block], chain: _edits)
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }

  void _takeCaret() {
    final caret = widget.views.caret.value;
    if (caret == null ||
        caret.view != widget.view.id ||
        caret.kind != BridgeBlockKind.math ||
        _stored == null) {
      return;
    }
    widget.views.caret.value = null;
    _open(caret.offset, caret.request);
  }

  void _open(int? offset, Object? request) {
    if (_stored == null) return;
    setState(() => _editing = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final focused = focusAfterWait(
        request,
        _focus,
        text: _text,
        selection: TextSelection.collapsed(
          offset: (offset ?? _text.text.length).clamp(0, _text.text.length),
        ),
      );
      if (!focused) setState(() => _editing = false);
    });
  }

  bool _move(int by, {bool below = false}) {
    final index = widget.views.indexOf(widget.view.id);
    if (index == null) return false;
    return widget.views.stepCaret(
      index,
      by,
      below: below,
      beforeMove: _focus.unfocus,
    );
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is KeyUpEvent || _composing || _stored == null) {
      return KeyEventResult.ignored;
    }
    final keys = HardwareKeyboard.instance;
    final selection = _text.selection;
    final text = _text.text;
    final at = selection.baseOffset;
    final edge =
        selection.isValid &&
        selection.isCollapsed &&
        !keys.isShiftPressed &&
        !keys.isMetaPressed &&
        !keys.isAltPressed;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowUp
          when edge && !text.substring(0, at).contains('\n'):
      case LogicalKeyboardKey.arrowLeft when edge && at == 0:
        return _move(-1) ? KeyEventResult.handled : KeyEventResult.ignored;
      case LogicalKeyboardKey.arrowDown
          when edge && !text.substring(at).contains('\n'):
        return _move(1, below: true)
            ? KeyEventResult.handled
            : KeyEventResult.ignored;
      case LogicalKeyboardKey.arrowRight when edge && at == text.length:
        return _move(1) ? KeyEventResult.handled : KeyEventResult.ignored;
      case LogicalKeyboardKey.escape:
        _focus.unfocus();
      case LogicalKeyboardKey.backspace when _text.text.isEmpty:
        unawaited(
          widget.views
              .turnIntoSection(
                widget.view,
                widget.views.indexOf(widget.view.id) ?? 0,
              )
              .then<void>((_) {}, onError: (Object _) {}),
        );
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final source = _text.text;
    final mono = TextStyle(
      fontFamily: WsMetrics.fontMono.first,
      fontSize: WsMetrics.fsMono,
      height: WsMetrics.lhMono / WsMetrics.fsMono,
      color: ws.text,
    );
    final formula = source.trim().isEmpty
        ? Text(
            'An empty formula',
            style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.textFaint),
          )
        : Math.tex(
            source,
            mathStyle: MathStyle.display,
            textStyle: TextStyle(fontSize: mathSize, color: ws.text),
            onErrorFallback: (error) => Column(
              key: const Key('math error'),
              children: [
                Text(source, style: mono.copyWith(color: ws.textFaint)),
                const SizedBox(height: WsMetrics.space1),
                Text(
                  error.messageWithType,
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    color: ws.danger,
                  ),
                ),
              ],
            ),
          );
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: _editing ? null : () => _open(null, widget.views.beginRequest()),
      child: Container(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space5,
          vertical: WsMetrics.space4,
        ),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
          border: Border.all(
            color: _editing ? ws.accent : Colors.transparent,
            width: 1.5,
          ),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Center(
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: formula,
              ),
            ),
            if (_editing)
              Padding(
                padding: const EdgeInsets.only(top: WsMetrics.space3),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Container(
                      key: _source,
                      padding: const EdgeInsets.symmetric(
                        horizontal: WsMetrics.space4,
                        vertical: WsMetrics.space3,
                      ),
                      decoration: BoxDecoration(
                        color: ws.code,
                        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                        border: Border.all(color: ws.accent, width: 1.5),
                      ),
                      child: TextField(
                        key: const Key('math source'),
                        controller: _text,
                        focusNode: _focus,
                        maxLines: null,
                        keyboardType: TextInputType.multiline,
                        style: mono,
                        decoration: InputDecoration.collapsed(
                          hintText: r'LaTeX, as \frac{a}{b}',
                          hintStyle: mono.copyWith(color: ws.textFaint),
                        ),
                      ),
                    ),
                    const SizedBox(height: WsMetrics.space1),
                    Text(
                      'The formula follows as you type · esc or a click '
                      'outside closes',
                      textAlign: TextAlign.right,
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textFaint,
                      ),
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}
