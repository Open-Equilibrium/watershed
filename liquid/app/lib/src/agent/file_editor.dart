import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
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
import 'line_band.dart';

const _saveAfter = Duration(milliseconds: 500);

typedef FileWrite = ({bool written, String? disk});
typedef _Gap = ({int end, List<BridgeReviewComment> comments, bool draft});
typedef _Band = ({GlobalKey key, FocusNode focus, ScrollController sideways});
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
    this.comments,
  });

  final FileFind find;
  final bool wrap;
  final bool readOnly;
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
  late final _text = _FileText(
    TextEditingValue(text: widget.edit?.text ?? widget.text),
    () => languageOf(widget.path),
    _across,
  );
  final _vertical = ScrollController();
  final _bands = <_Band>[];
  final _gapKeys = <GlobalKey>[];
  final _draft = GlobalKey();
  final _history = GlobalKey();
  final _around = FocusNode(canRequestFocus: false, skipTraversal: true);
  ({Offset from, Offset at})? _pressed;
  var _sliding = false;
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
    _around.dispose();
    _vertical.dispose();
    for (final band in _bands) {
      band.focus.dispose();
      band.sideways.dispose();
    }
    _pointer.dispose();
    super.dispose();
  }

  void _jump(int line) {
    if (!mounted || !_vertical.hasClients) return;
    final offset = _topOf((line - 1).clamp(0, _lines!.count - 1));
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
    final top = _topOf(line);
    if (top < view.pixels ||
        _bottomOf(line) > view.pixels + view.viewportDimension) {
      _vertical.jumpTo(
        (top - view.viewportDimension / 2)
            .clamp(0.0, view.maxScrollExtent)
            .toDouble(),
      );
    }
    final slider = _bands.first.sideways;
    if (!slider.hasClients) return;
    final sideways = slider.position;
    final at = sideways.maxScrollExtent == 0
        ? 0.0
        : (match.range.start - lines.starts[line]) * (WsMetrics.fsMono * 0.6);
    if (at < sideways.pixels ||
        at > sideways.pixels + sideways.viewportDimension) {
      slider.jumpTo(
        (at - sideways.viewportDimension / 2)
            .clamp(0.0, sideways.maxScrollExtent)
            .toDouble(),
      );
    }
  }

  void _refind() {
    final comments = widget.comments;
    if (comments == null || _text.text != _seen) return;
    final found = foundComments(comments.value, widget.path, _seen);
    if (!listEquals(found, comments.value)) comments.value = found;
  }

  void _changed() {
    if (_bands.length > 1) afterBuild(_follow);
    if (_text.text == _seen) return;
    if (widget.comments case final comments? when comments.value.isNotEmpty) {
      final moved = movedComments(
        comments.value,
        widget.path,
        _seen,
        _text.text,
      );
      if (!listEquals(moved, comments.value)) comments.value = moved;
    }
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

  List<_Gap> get _gaps {
    final saved = widget.comments?.value;
    if (saved == null || saved.isEmpty && _commenting == null) {
      return const [];
    }
    final shown = [...saved.where(commentShownIn(widget.path))];
    final last = _shown.count;
    int endOf(BridgeReviewComment comment) =>
        math.min(comment.endIndex + 1, last);
    final draft = _commenting?.end;
    final ends = {for (final comment in shown) endOf(comment), ?draft}.toList()
      ..sort();
    return [
      for (final end in ends)
        (
          end: end,
          comments: [
            for (final comment in shown)
              if (endOf(comment) == end) comment,
          ],
          draft: end == draft,
        ),
    ];
  }

  int _bandOf(int line) => _gaps.where((gap) => gap.end <= line).length;

  double _shiftOf(int line) {
    var shift = 0.0;
    for (final key in _gapKeys.take(_bandOf(line))) {
      final box = key.currentContext?.findRenderObject();
      if (box is RenderBox && box.hasSize) shift += box.size.height;
    }
    return shift;
  }

  double _topOf(int line) => _lines!.tops[line] + _shiftOf(line);

  double _bottomOf(int line) => _lines!.tops[line + 1] + _shiftOf(line);

  RenderLineBand? _boxOf(int band) =>
      _bands[band].key.currentContext?.findRenderObject() as RenderLineBand?;

  int _bandUnder(Offset at) {
    var under = 0;
    for (var band = 1; band <= _gaps.length; band++) {
      final box = _boxOf(band);
      if (box != null && box.localToGlobal(Offset.zero).dy <= at.dy) {
        under = band;
      }
    }
    return under;
  }

  TextEditingValue _across(TextEditingValue next) {
    final pressed = _pressed;
    if (pressed == null ||
        _bands.length < 2 ||
        next.text != _text.text ||
        !next.selection.isValid) {
      return next;
    }
    final band = _bandUnder(pressed.at);
    if (band == _bandUnder(pressed.from)) return next;
    final box = _boxOf(band)!;
    final end = box.localToGlobal(Offset(0, box.size.height - 1)).dy;
    final at = box.editable!.getPositionForPoint(
      Offset(pressed.at.dx, math.min(pressed.at.dy, end)),
    );
    return next.copyWith(
      selection: next.selection.copyWith(extentOffset: at.offset),
    );
  }

  void _follow() {
    if (_pressed != null) return;
    _slide(_bands.first.sideways);
    final focused = _bands.indexWhere((band) => band.focus.hasFocus);
    final selection = _text.selection;
    if (focused < 0 || !selection.isValid) return;
    final band = _bandOf(_shown.lineAt(selection.extentOffset));
    if (band != focused) _bands[band].focus.requestFocus();
  }

  void _slide(ScrollController from) {
    if (_sliding || !from.hasClients) return;
    _sliding = true;
    for (final (:sideways, focus: _, key: _) in _bands) {
      if (sideways.hasClients && sideways.offset != from.offset) {
        sideways.jumpTo(from.offset);
      }
    }
    _sliding = false;
  }

  _Band _band(int index) {
    while (_bands.length <= index) {
      final sideways = ScrollController();
      sideways.addListener(() => _slide(sideways));
      _bands.add((
        key: GlobalKey(),
        focus: FocusNode()..addListener(_refocused),
        sideways: sideways,
      ));
    }
    return _bands[index];
  }

  void _refocused() {
    if (mounted && _bands.length > 1) setState(() {});
  }

  void _step(Intent intent) => Actions.invoke(_history.currentContext!, intent);

  void _release() {
    final released = _pressed;
    _pointer.value = false;
    afterBuild(() {
      if (_pressed != released) return;
      _pressed = null;
      if (_bands.length > 1) _follow();
    });
  }

  double _beside(LineRange range, double height) {
    final view = _vertical.position;
    final top = _topOf(range.start - 1) - view.pixels - height;
    if (top >= 0) return top;
    final below = _bottomOf(range.end - 1) - view.pixels + WsMetrics.space1;
    final last = view.viewportDimension - height;
    return below <= last ? below : 0;
  }

  bool _inView(LineRange range) {
    final view = _vertical.position;
    return _bottomOf(range.end - 1) > view.pixels &&
        _topOf(range.start - 1) < view.pixels + view.viewportDimension;
  }

  void _comment(LineRange range, String text) {
    final comments = widget.comments!;
    comments.value = [
      ...comments.value,
      fileReviewComment(widget.path, _text.text, range, text),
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
      focusNode: _around,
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
          UndoHistory(
            value: _text,
            focusNode: _around,
            shouldChangeUndoStack: (before, now) =>
                now.selection.isValid &&
                (before == null ||
                    now.composing.isCollapsed && before.text != now.text),
            onTriggered: (value) => _text.value = value,
            child: SizedBox.shrink(key: _history),
          ),
          Listener(
            onPointerDown: (event) {
              _pressed = (from: event.position, at: event.position);
              _pointer.value = true;
            },
            onPointerMove: (event) => _pressed = (
              from: _pressed?.from ?? event.position,
              at: event.position,
            ),
            onPointerUp: (_) => _release(),
            onPointerCancel: (_) => _release(),
            child: _code(context, box.maxWidth),
          ),
          if (widget.comments != null) _overText(context),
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
    return Scrollbar(
      controller: _vertical,
      child: SingleChildScrollView(
        controller: _vertical,
        child: ListenableBuilder(
          listenable: Listenable.merge([_text, widget.comments]),
          builder: (context, _) {
            final gaps = _gaps;
            final focused = _bands.indexWhere((band) => band.focus.hasFocus);
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (var band = 0; band <= gaps.length; band++) ...[
                  _lineBand(context, band, gaps, focused, style),
                  if (band < gaps.length) _gap(band, gaps[band]),
                ],
              ],
            );
          },
        ),
      ),
    );
  }

  Widget _lineBand(
    BuildContext context,
    int index,
    List<_Gap> gaps,
    int focused,
    TextStyle style,
  ) {
    final tops = _shown.tops;
    final band = _band(index);
    final current = index == math.max(0, focused);
    final name = widget.readOnly ? 'file text' : 'file editor';
    final field = Actions(
      actions: {
        UndoTextIntent: CallbackAction<UndoTextIntent>(onInvoke: _step),
        RedoTextIntent: CallbackAction<RedoTextIntent>(onInvoke: _step),
      },
      child: TextField(
        key: index == 0 ? Key(name) : Key('$name ${index + 1}'),
        controller: _text,
        focusNode: band.focus..skipTraversal = !current,
        readOnly: widget.readOnly,
        maxLines: null,
        cursorWidth: _cursor,
        style: style,
        strutStyle: StrutStyle.fromTextStyle(style, forceStrutHeight: true),
        decoration: const InputDecoration.collapsed(hintText: ''),
      ),
    );
    return LineBand(
      key: band.key,
      top: index == 0 ? 0 : tops[gaps[index - 1].end],
      bottom: index == gaps.length ? null : tops[gaps[index].end],
      shaded: focused >= 0 && !current,
      child: ExcludeSemantics(
        excluding: !current,
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: _gutter,
              child: Text(
                _shown.numbers,
                textAlign: TextAlign.right,
                style: style.copyWith(color: context.ws.textFaint),
              ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: widget.wrap
                  ? field
                  : LayoutBuilder(
                      builder: (context, box) => SingleChildScrollView(
                        controller: band.sideways,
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

  Widget _gap(int index, _Gap gap) {
    while (_gapKeys.length <= index) {
      _gapKeys.add(GlobalKey());
    }
    return Padding(
      key: _gapKeys[index],
      padding: const EdgeInsets.fromLTRB(
        _gutter + WsMetrics.space3,
        WsMetrics.space1,
        WsMetrics.space3,
        WsMetrics.space1,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space1,
        children: [
          for (final comment in gap.comments)
            ReviewCommentBlock(
              comment: comment,
              note: commentStands(comment, _text.text, _shown.starts)
                  ? null
                  : linesChanged,
              onDelete: () => _delete(comment),
            ),
          if (_commenting case final range? when gap.draft)
            ReviewCommentBox(
              key: _draft,
              rangeLabel: fileRangeLabel(range),
              onCancel: () => setState(() => _commenting = null),
              onQuote: () => _comment(range, ''),
              onComment: (text) => _comment(range, text),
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

class _FileText extends CodeText {
  _FileText(super.value, super.language, this.across) : super.fromValue();

  final TextEditingValue Function(TextEditingValue next) across;

  ({List<TextRange> ranges, int active}) found = (ranges: const [], active: -1);
  Color? mark;

  @override
  set value(TextEditingValue next) => super.value = across(next);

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
    final marked = found.ranges.isEmpty || color == null
        ? span
        : markedText(span, found.ranges, found.active, color);
    final band = context.findAncestorWidgetOfExactType<LineBand>();
    return band == null ||
            !band.shaded ||
            !selection.isValid ||
            selection.isCollapsed
        ? marked
        : markedText(
            marked,
            [TextRange(start: selection.start, end: selection.end)],
            0,
            Theme.of(context).colorScheme.primary,
            strength: 0.4,
          );
  }
}
