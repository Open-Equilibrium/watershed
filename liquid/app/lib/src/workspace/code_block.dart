import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../editing/line_field.dart';
import '../editing/line_look.dart';
import '../editing/lines.dart';
import '../line_colours.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'language_picker.dart';
import 'text_block.dart';
import 'page_block.dart';
import 'page_find.dart';
import 'page_views.dart';
import 'paste.dart' show writeClipboard;
import 'workspace_state.dart';

const codeLines = 24;

const _indent = '  ';

int _lineStart(String text, int at) =>
    at == 0 ? 0 : text.lastIndexOf('\n', at - 1) + 1;

TextEditingValue newLine(TextEditingValue value) {
  final TextEditingValue(:text, :selection) = value;
  final start = _lineStart(text, selection.start);
  final indent = RegExp(r'^[ \t]*')
      .stringMatch(text.substring(start, selection.start))!;
  final insert = '\n$indent';
  return TextEditingValue(
    text: text.replaceRange(selection.start, selection.end, insert),
    selection: .collapsed(offset: selection.start + insert.length),
  );
}

TextEditingValue indentLines(TextEditingValue value, {required bool out}) {
  var TextEditingValue(:text, :selection) = value;
  var (start, end) = (selection.start, selection.end);
  final last = end > start && text.codeUnitAt(end - 1) == 0x0A ? end - 1 : end;
  final starts = [_lineStart(text, start)];
  for (
    var next = text.indexOf('\n', starts.last);
    next >= 0 && next < last;
    next = text.indexOf('\n', starts.last)
  ) {
    starts.add(next + 1);
  }
  int moved(int at, int line, int by) => by > 0
      ? (at >= line ? at + by : at)
      : (at > line ? at - math.min(-by, at - line) : at);
  for (final line in starts.reversed) {
    var by = _indent.length;
    if (out) {
      by = 0;
      while (by < _indent.length &&
          line + by < text.length &&
          text.codeUnitAt(line + by) == 0x20) {
        by++;
      }
      text = text.replaceRange(line, line + by, '');
      by = -by;
    } else {
      text = text.replaceRange(line, line, _indent);
    }
    (start, end) = (moved(start, line, by), moved(end, line, by));
  }
  return TextEditingValue(
    text: text,
    selection: TextSelection(baseOffset: start, extentOffset: end),
  );
}

class const CodeBlock({
  super.key,
  required super.views,
  required super.view,
  required final int index,
}) extends PageBlock {
  @override
  State<CodeBlock> createState() => _CodeBlockState();
}

class _CodeBlockState()
    extends TextBlockState<CodeBlock>
    with AutomaticKeepAliveClientMixin<CodeBlock> {
  this : super(.code, 'Code Block');

  String _language = '';
  String? _coloured;
  LineColours _colours = LineColours('');
  final _field = GlobalKey<LineFieldState>();

  void _color(Lines lines, LineSplice? splice) {
    if (_coloured == _language) return _colours.follow(lines, splice);
    _coloured = _language;
    _colours = LineColours(_language)..follow(lines, null);
  }

  LineLook _look(int line, Lines lines) {
    if (_coloured != _language) _color(lines, null);
    return LineLook(pieces: _colours.pieces(context, lines, line));
  }

  @override
  Rect? caretRect() => _field.currentState?.caretRect;

  @override
  void received(BridgeAnswer answer) => _language = answer.language ?? '';
  @override
  void initState() {
    super.initState();
    focus.addListener(_redraw);
    widget.views.find.addListener(updateKeepAlive);
    widget.views.ready.addListener(_redraw);
  }

  @override
  void dispose() {
    widget.views.find.removeListener(updateKeepAlive);
    widget.views.ready.removeListener(_redraw);
    super.dispose();
  }

  @override
  bool get wantKeepAlive => focus.hasFocus || widget.views.find.keeps(focus);
  void _redraw() {
    updateKeepAlive();
    if (focus.hasFocus) _field.currentState?.revealCaret();
    if (mounted) setState(() {});
  }

  @override
  void takeCaret() {
    final caret = widget.views.caret.value;
    if (caret == null ||
        caret.view != widget.view.id ||
        caret.kind != .code ||
        !loaded) {
      return;
    }
    if (!_editable) {
      setState(() {});
      afterBuild(takeCaret);
      return;
    }
    widget.views.caret.value = null;
    focus.requestFocus();
    controller.selection = .collapsed(
      offset: caret.offset.clamp(0, controller.text.length),
    );
    _field.currentState?.revealCaret();
  }

  bool get _editable => loaded && widget.views.ready.value;

  @override
  KeyEventResult onKey(KeyEvent event) {
    if (event is KeyUpEvent || composing || !loaded) {
      return .ignored;
    }
    if (!widget.views.ready.value) return .handled;
    final keys = HardwareKeyboard.instance;
    if (keys.isMetaPressed || keys.isControlPressed || keys.isAltPressed) {
      return .ignored;
    }
    final value = controller.value;
    final selection = value.selection;
    if (!selection.isValid) return .ignored;
    final key = event.logicalKey;
    if (key == .tab) {
      _edit(indentLines(value, out: keys.isShiftPressed));
      return .handled;
    }
    if (keys.isShiftPressed) return .ignored;
    final text = value.text;
    switch (key) {
      case .enter || .numpadEnter:
        _edit(newLine(value));
      case .escape:
        _leave();
      case .backspace when text.isEmpty:
        widget.views.turnIntoSection(widget.view, widget.index).ignore();
      default:
        return moveAtEdge(key, widget.index);
    }
    return .handled;
  }

  void _edit(TextEditingValue value) {
    edit(value);
    _field.currentState?.revealCaret();
  }

  void _leave() {
    final below = widget.views.textFrom(widget.index + 1, 1);
    if (below == null) {
      focus.unfocus();
    } else {
      widget.views.moveCaret(Caret(below.id, 0));
    }
  }

  void _copy() => unawaited(writeClipboard(controller.text));

  void _choose(String language) {
    setState(() => _language = language);
    widget.views.write(
      mutation(
        .setCodeLanguage,
        page: widget.views.page,
        block: widget.view.block,
        text: language,
      ),
      [widget.view.block],
    ).ignore();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final ws = context.ws;
    final header = Container(
      height: _headerHeight,
      padding: const EdgeInsetsDirectional.only(
        start: WsMetrics.space4,
        end: WsMetrics.space2,
      ),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(LucideIcons.code, size: WsMetrics.iconMd, color: ws.textMuted),
          LanguagePicker(
            language: _language,
            onChosen: _choose,
            returnTo: () => focus,
          ),
          Expanded(
            child: OneLine('· snippet, never runs', compactStyle(ws.textFaint)),
          ),
          MenuButton<VoidCallback>(
            key: const Key('code options'),
            tooltip: 'More actions',
            icon: LucideIcons.ellipsis,
            end: true,
            onSelected: (run) => run(),
            entries: (choose) => [
              MenuRow(
                key: const Key('copy code'),
                icon: LucideIcons.copy,
                label: 'Copy',
                onTap: () => choose(_copy),
              ),
            ],
          ),
        ],
      ),
    );
    final code = !loaded
        ? const LoadingRow()
        : ConstrainedBox(
            constraints: const BoxConstraints(
              maxHeight: codeLines * WsMetrics.lhCode,
            ),
            child: KeyedSubtree(
              key: const Key('code'),
              child: LineField(
                marks: FindOnPage.marks(context, widget.view.id, _field),
                key: _field,
                controller: controller,
                focusNode: focus,
                style: codeStyle(context),
                readOnly: !_editable,
                wrap: false,
                onLines: _color,
                look: _look,
                hint: 'Code',
              ),
            ),
          );
    return Container(
      margin: const .symmetric(vertical: WsMetrics.space1),
      clipBehavior: .antiAlias,
      decoration: BoxDecoration(
        color: ws.recess,
        borderRadius: .circular(WsMetrics.radius),
        border: .all(color: ws.border),
        boxShadow: focus.hasFocus ? focusRing(ws) : null,
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          header,
          Padding(
            padding: const .fromLTRB(14, 10, 14, WsMetrics.space4),
            child: code,
          ),
        ],
      ),
    );
  }
}

const double _headerHeight = 34;
