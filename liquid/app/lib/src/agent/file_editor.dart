import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../diff/review_comment_views.dart';
import '../editing/line_field.dart';
import '../editing/line_input.dart' show changeBetween;
import '../editing/line_look.dart';
import '../editing/lines.dart';
import '../highlight.dart';
import '../line_colours.dart';
import '../rust/api/session.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'file_find.dart';
import 'file_selection.dart';
import 'files_panel.dart' show FileEdit;

const _saveAfter = Duration(milliseconds: 500);

typedef FileWrite = ({bool written, String? disk});
typedef OpenEditor = ({VoidCallback flush, ValueGetter<String> text});

double _gutter(BuildContext context) =>
    MediaQuery.textScalerOf(context).scale(44);

double _textStart(BuildContext context) => _gutter(context) + WsMetrics.space3;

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
    this.markLine = false,
    this.comments,
  });

  final FileFind find;
  final bool wrap;
  final bool readOnly;
  final bool markLine;
  final ValueNotifier<List<BridgeReviewComment>>? comments;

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
  late final _text = TextEditingController(
    text: widget.edit?.text ?? widget.text,
  );
  late final _colours = LineColours(languageOf(widget.path));
  final _field = GlobalKey<LineFieldState>();
  final _focus = FocusNode(debugLabel: 'File text');
  final _vertical = ScrollController();
  final _draft = GlobalKey();
  final _pointer = ValueNotifier(false);
  late final OpenEditor _open = (flush: _flush, text: () => _text.text);
  LineRange? _commenting;
  TextSelection? _dismissed;
  var _within = false;
  late var _steps = widget.find.steps;
  late String _saved = widget.edit?.baseline ?? widget.text;
  late String _sent = _saved;
  late String _seen;
  Timer? _timer;
  var _replaced = false;

  @override
  void initState() {
    super.initState();
    _seen = _text.text;
    _text.addListener(_changed);
    widget.find.addListener(_found);
    afterBuild(() => widget.find.read([_text.text]));
    widget.comments?.addListener(_refind);
    afterBuild(_refind);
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
    if (widget.comments != old.comments) {
      old.comments?.removeListener(_refind);
      widget.comments?.addListener(_refind);
      afterBuild(_refind);
    }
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
    widget.comments?.removeListener(_refind);
    _text.dispose();
    _focus.dispose();
    _vertical.dispose();
    _pointer.dispose();
    super.dispose();
  }

  void _jump(int line) {
    final field = _field.currentState;
    if (field == null) return;
    final at = (line - 1).clamp(0, field.lines.count - 1);
    field.reveal(TextRange.collapsed(field.lines.startOf(at)), alignment: 0);
  }

  void _found() {
    setState(() {});
    final find = widget.find;
    if (_steps == find.steps) return;
    _steps = find.steps;
    final field = _field.currentState;
    if (find.match case (:final range, text: _)? when field != null) {
      final line = field.lines.lineAt(range.start);
      field.reveal(range, alignment: _whole(line) ? null : 0.5);
    }
  }

  Rect _linesRect(LineRange range) =>
      _field.currentState!.rectOfLines(range.start - 1, range.end - 1);

  bool _whole(int line) {
    final rect = _field.currentState!.rectOfLines(line, line);
    return rect.top >= 0 && rect.bottom <= _vertical.position.viewportDimension;
  }

  Lines _linesOf(String text) {
    final shown = _field.currentState?.lines;
    return shown != null && shown.text == text ? shown : Lines(text);
  }

  void _refind() {
    setState(() {});
    final comments = widget.comments;
    if (comments == null || comments.value.isEmpty) return;
    final lines = _linesOf(_text.text);
    final found = foundComments(comments.value, widget.path, lines);
    if (!listEquals(found, comments.value)) comments.value = found;
  }

  void _changed() {
    final text = _text.text;
    if (text == _seen) return;
    final comments = widget.comments;
    if (comments != null && comments.value.isNotEmpty || _commenting != null) {
      final before = _linesOf(_seen);
      final after = Lines(text);
      final at = _text.selection.extentOffset;
      final change = changeBetween(_seen, text, at);
      _seen = text;
      if (_commenting case final range?) {
        setState(() => _commenting = movedRange(range, before, change, after));
      }
      if (comments != null) {
        final moved = movedComments(
          comments.value,
          widget.path,
          before,
          change,
          after,
        );
        if (!listEquals(moved, comments.value)) comments.value = moved;
      }
    }
    _seen = text;
    widget.find.read([text]);
    widget.unsaved.value = text != _saved;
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

  LineRange? get _selected {
    final selection = _text.selection;
    final lines = _field.currentState?.lines;
    if (lines == null || !selection.isValid || selection.isCollapsed) {
      return null;
    }
    final first = lines.lineAt(selection.start);
    final last = lines.lineAt(selection.end);
    return (
      start: first + 1,
      end: last > first && lines.startOf(last) == selection.end
          ? last
          : last + 1,
    );
  }

  double _beside(LineRange range, double height) {
    final lines = _linesRect(range);
    final top = lines.top - height;
    if (top >= 0) return top;
    final below = lines.bottom + WsMetrics.space1;
    final last = _vertical.position.viewportDimension - height;
    return below <= last ? below : 0;
  }

  bool _inView(LineRange range) {
    final lines = _linesRect(range);
    return lines.bottom > 0 && lines.top < _vertical.position.viewportDimension;
  }

  void _comment(LineRange range, String text) {
    final comments = widget.comments!;
    comments.value = [
      ...comments.value,
      fileReviewComment(widget.path, _linesOf(_text.text), range, text),
    ];
    _text.selection = TextSelection.collapsed(
      offset: _text.selection.extentOffset,
    );
    setState(() => _commenting = null);
  }

  Widget _overText(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_text, _vertical, _pointer]),
    builder: (context, _) {
      final range = _selected;
      if (range == null ||
          _commenting != null ||
          !_within ||
          _pointer.value ||
          _dismissed == _text.selection ||
          !_inView(range)) {
        return const SizedBox.shrink();
      }
      return Positioned(
        top: _beside(range, FileSelectionBar.height),
        left: _textStart(context),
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
  Widget build(BuildContext context) => Focus(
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
      fit: StackFit.expand,
      children: [
        Listener(
          onPointerDown: (_) => _pointer.value = true,
          onPointerUp: (_) => _pointer.value = false,
          onPointerCancel: (_) => _pointer.value = false,
          child: KeyedSubtree(
            key: Key(widget.readOnly ? 'file text' : 'file editor'),
            child: _code(context),
          ),
        ),
        if (widget.comments != null) _overText(context),
      ],
    ),
  );

  Widget _code(BuildContext context) {
    final ws = context.ws;
    final style = monoStyle(context);
    final numbers = style.copyWith(color: ws.textFaint);
    final found = widget.find.inText(0);
    return LineField(
      key: _field,
      controller: _text,
      focusNode: _focus,
      style: style,
      readOnly: widget.readOnly,
      wrap: widget.wrap,
      height: LineHeight.fill,
      scrollController: _vertical,
      onLines: _colours.follow,
      look: (line, lines) => LineLook(
        pieces: _colours.pieces(context, lines, line),
        color: widget.markLine && line + 1 == widget.line
            ? ws.accentSubtle
            : null,
      ),
      marks: [
        for (final (index, range) in found.ranges.indexed)
          LineMark(
            range,
            ws.warning.withValues(alpha: index == found.active ? 0.6 : 0.25),
          ),
      ],
      gutter: (context, line) => Padding(
        padding: const EdgeInsets.only(right: WsMetrics.space3),
        child: SizedBox(
          width: _gutter(context),
          child: Text(
            '${line + 1}',
            textAlign: TextAlign.right,
            softWrap: false,
            style: numbers,
          ),
        ),
      ),
      row: _row,
    );
  }

  Widget? _row(BuildContext context, int line) {
    final lines = _linesOf(_text.text);
    final end = line + 1;
    final comments = [
      for (final comment in widget.comments?.value ?? const [])
        if (commentShownIn(widget.path)(comment) &&
            math.min(comment.endIndex + 1, lines.count) == end)
          comment,
    ];
    final draft = _commenting?.end == end ? _commenting : null;
    if (comments.isEmpty && draft == null) return null;
    return Padding(
      padding: EdgeInsets.fromLTRB(
        _textStart(context),
        WsMetrics.space1,
        WsMetrics.space3,
        WsMetrics.space1,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space1,
        children: [
          for (final comment in comments)
            ReviewCommentBlock(
              comment: comment,
              note: commentStands(comment, lines) ? null : linesChanged,
              onDelete: () => _delete(comment),
            ),
          if (draft != null)
            ReviewCommentBox(
              key: _draft,
              rangeLabel: fileRangeLabel(draft),
              onCancel: () => setState(() => _commenting = null),
              onQuote: () => _comment(draft, ''),
              onComment: (text) => _comment(draft, text),
            ),
        ],
      ),
    );
  }

  void _delete(BridgeReviewComment comment) {
    final comments = widget.comments!;
    comments.value = [
      for (final other in comments.value)
        if (!identical(other, comment)) other,
    ];
  }
}
