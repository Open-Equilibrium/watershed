import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_math_fork/flutter_math.dart';

import '../rust/api/workspace.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'text_block.dart';
import 'text_edit.dart';
import 'page_block.dart';

const mathSize = 20.0;

class MathBlock extends PageBlock {
  const MathBlock({super.key, required super.views, required super.view});

  @override
  State<MathBlock> createState() => _MathBlockState();
}

class _MathBlockState extends TextBlockState<MathBlock> {
  _MathBlockState() : super(BridgeQueryKind.math, 'Math Block');

  bool _editing = false;
  @override
  void initState() {
    super.initState();
    focus.addListener(_left);
    widget.views.state.pendingPlacementsDropped.addListener(_forgetOpen);
  }

  @override
  void dispose() {
    widget.views.state.pendingPlacementsDropped.removeListener(_forgetOpen);
    super.dispose();
  }

  void _left() {
    if (focus.hasFocus) return;
    if (_editing && mounted) setState(() => _editing = false);
  }

  @override
  void received(BridgeAnswer answer, String? stored) {
    if (!composing) return;
    final text = answer.text!;
    if (stored != null) {
      final composing = controller.value.composing;
      final typed = controller.value.text.substring(
        composing.start,
        composing.end,
      );
      final at = rebased(composing.start, stored, text);
      showValue(
        TextEditingValue(
          text: text.replaceRange(at, at, typed),
          selection: TextSelection.collapsed(offset: at + typed.length),
          composing: TextRange(start: at, end: at + typed.length),
        ),
      );
    } else if (controller.text != text) {
      showValue(
        TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(
            offset: controller.selection.baseOffset.clamp(0, text.length),
          ),
        ),
      );
    }
  }

  @override
  void typed() {
    if (loaded) setState(() {});
    super.typed();
  }

  @override
  void takeCaret() {
    final caret = widget.views.caret.value;
    if (caret == null ||
        caret.view != widget.view.id ||
        caret.kind != BridgeBlockKind.math ||
        !loaded) {
      return;
    }
    widget.views.caret.value = null;
    _open(caret.offset);
  }

  bool _opening = false;

  void _forgetOpen() {
    if (!_opening) return;
    _opening = false;
    setState(() => _editing = false);
  }

  void _open(int? offset) {
    if (!loaded) return;
    setState(() => _editing = true);
    _opening = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_opening) return;
      _opening = false;
      focus.requestFocus();
      controller.selection = TextSelection.collapsed(
        offset: (offset ?? controller.text.length).clamp(
          0,
          controller.text.length,
        ),
      );
    });
  }

  @override
  KeyEventResult onKey(KeyEvent event) {
    if (event is KeyUpEvent || composing || !loaded) {
      return KeyEventResult.ignored;
    }
    final keys = HardwareKeyboard.instance;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.escape:
        focus.unfocus();
      case LogicalKeyboardKey.backspace when controller.text.isEmpty:
        unawaited(
          widget.views
              .turnIntoSection(
                widget.view,
                widget.views.indexOf(widget.view.id) ?? 0,
              )
              .then<void>((_) {}, onError: (Object _) {}),
        );
      default:
        if (keys.isShiftPressed || keys.isMetaPressed || keys.isAltPressed) {
          return KeyEventResult.ignored;
        }
        return moveAtEdge(
          event.logicalKey,
          widget.views.indexOf(widget.view.id),
          beforeMove: focus.unfocus,
        );
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final source = controller.text;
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
      onTap: _editing ? null : () => _open(null),
      child: Container(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space5,
          vertical: WsMetrics.space4,
        ),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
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
                      key: fieldKey,
                      padding: const EdgeInsets.symmetric(
                        horizontal: WsMetrics.space4,
                        vertical: WsMetrics.space3,
                      ),
                      decoration: BoxDecoration(
                        color: ws.recess,
                        borderRadius: BorderRadius.circular(WsMetrics.radius),
                        border: Border.all(color: ws.accent, width: 1.5),
                      ),
                      child: TextField(
                        key: const Key('math source'),
                        controller: controller,
                        focusNode: focus,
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
