import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../diff/review_comment_views.dart';
import '../found_text.dart';
import '../highlight.dart';
import '../rust/api/session.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/code_block.dart';
import 'code_lines.dart';
import 'file_find.dart';
import 'file_selection.dart';
import 'files_panel.dart' show FileEdit;

const _saveAfter = Duration(milliseconds: 500);

typedef FileWrite = ({bool written, String? disk});
typedef OpenEditor = ({VoidCallback flush, ValueGetter<String> text});

const _gutter = 44.0;
const _cursor = 2.0;

class FileEditor extends StatefulWidget {
  const FileEditor({
    super.key,
    required this.path,
    required this.text,
    this.edit,
    required this.line,
    required this.opens,
    required this.write,
    required this.unsaved,
    required this.register,
    required this.unregister,
    required this.find,
    required this.wrap,
    this.readOnly = false,
    this.onComment,
  });

  final FileFind find;
  final bool wrap;
  final bool readOnly;
  final ValueChanged<BridgeReviewComment>? onComment;

  final String path;
  final String text;
  final FileEdit? edit;
  final int? line;
  final int opens;
  final Future<FileWrite> Function(String text, String baseline) write;
  final ValueNotifier<bool> unsaved;
  final ValueChanged<OpenEditor> register;
  final ValueChanged<OpenEditor> unregister;

  @override
  State<FileEditor> createState() => _FileEditorState();
}

class _FileEditorState extends State<FileEditor> {
  late final _text = _FileText(
    TextEditingValue(text: widget.edit?.text ?? widget.text),
    () => languageOf(widget.path),
  );
  final _vertical = ScrollController();
  final _horizontal = ScrollController();
  final _pointer = ValueNotifier(false);
  late final OpenEditor _open = (flush: _flush, text: () => _text.text);
  CodeLines? _lines;
  double? _wrapAt;
  LineRange? _commenting;
  TextSelection? _dismissed;
  var _within = false;
  late var _steps = widget.find.steps;
  late String _saved = widget.edit?.baseline ?? widget.text;
  late String _sent = _saved;
  late String _seen = _text.text;
  Timer? _timer;
  var _replaced = false;

  @override
  void initState() {
    super.initState();
    _text.addListener(_changed);
    widget.find.addListener(_found);
    afterBuild(() => widget.find.read([_text.text]));
    widget.register(_open);
    _jumpLater();
    if (widget.edit != null) {
      afterBuild(() => widget.unsaved.value = _text.text != _saved);
      _timer = Timer(_saveAfter, _flush);
    }
  }

  @override
  void didUpdateWidget(FileEditor old) {
    super.didUpdateWidget(old);
    if (widget.opens != old.opens) _jumpLater();
  }

  void _jumpLater() {
    final line = widget.line;
    if (line != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _jump(line));
    }
  }

  @override
  void dispose() {
    _flush();
    widget.unregister(_open);
    widget.find.removeListener(_found);
    _text.dispose();
    _vertical.dispose();
    _horizontal.dispose();
    _pointer.dispose();
    super.dispose();
  }

  void _jump(int line) {
    if (!mounted || !_vertical.hasClients) return;
    final tops = _lines!.tops;
    final offset = tops[(line - 1).clamp(0, tops.length - 1)];
    _vertical.jumpTo(
      offset.clamp(0.0, _vertical.position.maxScrollExtent).toDouble(),
    );
  }

  void _found() {
    setState(() {});
    final find = widget.find;
    if (_steps == find.steps) return;
    _steps = find.steps;
    final match = find.match;
    final lines = _lines;
    if (match == null || lines == null || !_vertical.hasClients) return;
    final line = lines.lineAt(match.range.start);
    final view = _vertical.position;
    if (lines.tops[line] < view.pixels ||
        lines.tops[line + 1] > view.pixels + view.viewportDimension) {
      _vertical.jumpTo(
        (lines.tops[line] - view.viewportDimension / 2)
            .clamp(0.0, view.maxScrollExtent)
            .toDouble(),
      );
    }
    if (!_horizontal.hasClients) return;
    final sideways = _horizontal.position;
    final at = sideways.maxScrollExtent == 0
        ? 0.0
        : (match.range.start - lines.starts[line]) * (WsMetrics.fsMono * 0.6);
    if (at < sideways.pixels ||
        at > sideways.pixels + sideways.viewportDimension) {
      _horizontal.jumpTo(
        (at - sideways.viewportDimension / 2)
            .clamp(0.0, sideways.maxScrollExtent)
            .toDouble(),
      );
    }
  }

  void _changed() {
    if (_text.text == _seen) return;
    if (_commenting case final range?) {
      _commenting = movedRange(range, _seen, _text.text);
    }
    _seen = _text.text;
    widget.find.read([_seen]);
    widget.unsaved.value = _text.text != _saved;
    _timer?.cancel();
    _timer = Timer(_saveAfter, _flush);
  }

  void _flush() {
    _timer?.cancel();
    _timer = null;
    final text = _text.text;
    if (_replaced || text == _sent) return;
    _sent = text;
    unawaited(
      widget.write(text, _saved).then((result) {
        if (result.disk != null) {
          _replaced = true;
          return;
        }
        if (result.written) {
          _saved = text;
        } else if (_sent == text) {
          _sent = _saved;
        }
        if (mounted) widget.unsaved.value = _text.text != _saved;
      }),
    );
  }

  CodeLines get _shown {
    final width = _wrapAt;
    final style = monoStyle(context);
    final scaler = MediaQuery.textScalerOf(context);
    final known = _lines;
    return known != null && known.matches(_text.text, style, scaler, width)
        ? known
        : _lines = CodeLines(
            _text.text,
            style: style,
            scaler: scaler,
            width: width,
          );
  }

  LineRange? get _selected {
    final selection = _text.selection;
    final lines = _lines;
    if (lines == null || !selection.isValid || selection.isCollapsed) {
      return null;
    }
    final first = lines.lineAt(selection.start);
    final last = lines.lineAt(selection.end);
    return (
      start: first + 1,
      end: last > first && lines.starts[last] == selection.end
          ? last
          : last + 1,
    );
  }

  double _beside(LineRange range, double height) {
    final lines = _lines!;
    final view = _vertical.position;
    final top = lines.tops[range.start - 1] - view.pixels - height;
    if (top >= 0) return top;
    final below = lines.tops[range.end] - view.pixels + WsMetrics.space1;
    final last = view.viewportDimension - height;
    return below <= last ? below : 0;
  }

  bool _inView(LineRange range) {
    final lines = _lines!;
    final view = _vertical.position;
    return lines.tops[range.end] > view.pixels &&
        lines.tops[range.start - 1] < view.pixels + view.viewportDimension;
  }

  void _comment(LineRange range, String text) {
    widget.onComment!(fileReviewComment(widget.path, _text.text, range, text));
    _text.selection = TextSelection.collapsed(
      offset: _text.selection.extentOffset,
    );
    setState(() => _commenting = null);
  }

  Widget _overText(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_text, _vertical, _pointer]),
    builder: (context, _) {
      if (_commenting case final range?) {
        const height = 150.0;
        final top = _shown.tops[range.end] - _vertical.offset;
        final last = _vertical.position.viewportDimension - height;
        return Positioned(
          top: top.clamp(0.0, math.max(0.0, last)),
          left: _gutter,
          right: WsMetrics.space3,
          child: Material(
            type: MaterialType.transparency,
            child: ReviewCommentBox(
              rangeLabel: fileRangeLabel(range),
              onCancel: () => setState(() => _commenting = null),
              onComment: (text) => _comment(range, text),
            ),
          ),
        );
      }
      final range = _selected;
      if (range == null ||
          !_within ||
          _pointer.value ||
          _dismissed == _text.selection ||
          !_inView(range)) {
        return const SizedBox.shrink();
      }
      return Positioned(
        top: _beside(range, FileSelectionBar.height),
        left: _gutter + WsMetrics.space3,
        child: TextFieldTapRegion(
          child: FileSelectionBar(
            onQuote: () => _comment(range, ''),
            onComment: () => setState(() => _commenting = range),
          ),
        ),
      );
    },
  );

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (within) => setState(() => _within = within),
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.escape ||
            _selected == null ||
            _dismissed == _text.selection) {
          return KeyEventResult.ignored;
        }
        setState(() => _dismissed = _text.selection);
        return KeyEventResult.handled;
      },
      child: Stack(
        children: [
          Listener(
            onPointerDown: (_) => _pointer.value = true,
            onPointerUp: (_) => _pointer.value = false,
            onPointerCancel: (_) => _pointer.value = false,
            child: _code(context, box.maxWidth),
          ),
          if (widget.onComment != null) _overText(context),
        ],
      ),
    ),
  );

  Widget _code(BuildContext context, double width) {
    final ws = context.ws;
    final style = monoStyle(context);
    final text = widget.wrap ? width - _gutter - WsMetrics.space3 : null;
    _wrapAt = text == null ? null : text - _cursor - 1;
    _text
      ..found = widget.find.inText(0)
      ..mark = ws.warning;
    final field = TextField(
      key: widget.readOnly ? const Key('file text') : const Key('file editor'),
      controller: _text,
      readOnly: widget.readOnly,
      maxLines: null,
      cursorWidth: _cursor,
      style: style,
      strutStyle: StrutStyle.fromTextStyle(style, forceStrutHeight: true),
      decoration: const InputDecoration.collapsed(hintText: ''),
    );
    return Scrollbar(
      controller: _vertical,
      child: SingleChildScrollView(
        controller: _vertical,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: _gutter,
              child: ListenableBuilder(
                listenable: _text,
                builder: (context, _) => Text(
                  _shown.numbers,
                  textAlign: TextAlign.right,
                  style: style.copyWith(color: ws.textFaint),
                ),
              ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: text != null
                  ? field
                  : LayoutBuilder(
                      builder: (context, box) => SingleChildScrollView(
                        controller: _horizontal,
                        scrollDirection: Axis.horizontal,
                        child: ConstrainedBox(
                          constraints: BoxConstraints(minWidth: box.maxWidth),
                          child: IntrinsicWidth(child: field),
                        ),
                      ),
                    ),
            ),
          ],
        ),
      ),
    );
  }
}

class _FileText extends CodeText {
  _FileText(super.value, super.language) : super.fromValue();

  ({List<TextRange> ranges, int active}) found = (ranges: const [], active: -1);
  Color? mark;

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final span = super.buildTextSpan(
      context: context,
      style: style,
      withComposing: withComposing,
    );
    final color = mark;
    return found.ranges.isEmpty || color == null
        ? span
        : markedText(span, found.ranges, found.active, color);
  }
}
