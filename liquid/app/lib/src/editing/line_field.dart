import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import '../theme/theme.dart';
import 'line_heights.dart';
import 'line_history.dart';
import 'line_input.dart';
import 'line_list.dart';
import 'line_look.dart';
import 'line_text.dart';
import 'lines.dart';
import 'text_change.dart';

part 'line_actions.dart';
part 'line_view.dart';

enum LineHeight { fill, fit, whole }

typedef LineLooks = LineLook Function(int line, Lines lines);

@immutable
class LineMark {
  const LineMark(this.range, this.color, {this.wave = false});

  final TextRange range;
  final Color color;
  final bool wave;
}

bool inTextField(BuildContext? context) =>
    context?.findAncestorWidgetOfExactType<EditableText>() != null ||
    context?.findAncestorWidgetOfExactType<LineField>() != null &&
        context?.findAncestorWidgetOfExactType<LineSolid>() == null;

bool get textFieldFocused => inTextField(primaryFocus?.context);

class LineField extends StatefulWidget {
  const LineField({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.style,
    this.look,
    this.onLines,
    this.onChanged,
    this.inputFormatters = const [],
    this.readOnly = false,
    this.wrap = true,
    this.prose = false,
    this.height = LineHeight.fit,
    this.minLines = 1,
    this.inputWindow = 4000,
    this.gutter,
    this.row,
    this.marks = const [],
    this.history,
    this.onEdit,
    this.onHover,
    this.onTag,
    this.onDrag,
    this.onMenu,
    this.hint,
    this.label,
    this.semanticHint,
    this.validation = SemanticsValidationResult.none,
    this.padding = EdgeInsets.zero,
    this.scrollController,
    this.sidewaysController,
  });

  final TextEditingController controller;
  final FocusNode focusNode;
  final TextStyle style;
  final LineLooks? look;
  final void Function(Lines lines, LineSplice? splice)? onLines;
  final ValueChanged<String>? onChanged;
  final List<TextInputFormatter> inputFormatters;
  final bool readOnly;
  final bool wrap;
  final bool prose;
  final LineHeight height;
  final int minLines;
  final int? inputWindow;
  final Widget Function(BuildContext context, int line)? gutter;
  final Widget? Function(BuildContext context, int line)? row;
  final List<LineMark> marks;
  final LineHistory? history;
  final void Function(TextChange change, TextEditingValue before)? onEdit;
  final void Function(Object tag, bool over)? onHover;
  final ValueChanged<Object>? onTag;
  final bool Function(Offset global)? onDrag;
  final ValueChanged<Offset>? onMenu;
  final String? hint;
  final String? label;
  final String? semanticHint;
  final SemanticsValidationResult validation;
  final EdgeInsets padding;
  final ScrollController? scrollController;
  final ScrollController? sidewaysController;

  @override
  State<LineField> createState() => LineFieldState();
}

typedef _Goal = ({double x, TextPosition at});

class LineFieldState extends State<LineField>
    with AutomaticKeepAliveClientMixin
    implements LineOwner {
  static LineFieldState? of(BuildContext? context) =>
      inTextField(context) &&
          context?.findAncestorWidgetOfExactType<EditableText>() == null
      ? context?.findAncestorStateOfType<LineFieldState>()
      : null;

  static ({LineFieldState field, int line})? lineOf(BuildContext context) {
    final view = context.findAncestorWidgetOfExactType<_LineView>();
    final line = view?.field._indexes[view.id];
    return line == null ? null : (field: view!.field, line: line);
  }

  static const _blink = Duration(milliseconds: 500);

  late Lines _lines;
  late TextEditingValue _value;
  late final LineHeights _heights;
  late final LineInput _input;
  var _ids = <int>[];
  var _nextId = 0;
  final _indexes = <int, int>{};
  final _built = <int, _Built>{};
  final _texts = <int, RenderLineText>{};
  final _states = <int, _LineViewState>{};
  final _ink = _Tick();
  final _view = GlobalKey();
  final _scrollable = GlobalKey<ScrollableState>();
  final _menu = ContextMenuController();
  final _ownScroll = ScrollController();
  final _ownSideways = ScrollController();
  LineHistory? _ownHistory;
  final _scrollableAcross = GlobalKey<ScrollableState>();
  EdgeDraggingAutoScroller? _edgeDown;
  EdgeDraggingAutoScroller? _edgeAcross;
  EdgeDraggingAutoScroller? _edgeAround;
  ViewportOffset? _sideways;
  ({String text, TextChange? change})? _known;
  Timer? _blinking;
  var _lit = true;
  var _inHistory = false;
  _Goal? _goal;
  final _wide = <int, double>{};
  var _textWidth = 0.0;
  var _style = const TextStyle();
  var _lineHeight = 0.0;
  var _charWidth = 0.0;
  int? _heldLine;
  Offset? _dragged;
  TextSelection? _dragFrom;
  var _dragTaps = 1;
  Offset _menuAt = Offset.zero;
  var _placing = false;
  var linesLaidOut = 0;

  Lines get lines => _lines;
  TextEditingValue get value => _value;
  LineHistory get history => widget.history ?? (_ownHistory ??= LineHistory());
  ScrollController get _scroll => widget.scrollController ?? _ownScroll;
  ScrollController get _across => widget.sidewaysController ?? _ownSideways;
  bool get _focused => widget.focusNode.hasFocus;
  int get _caretLine => _value.selection.isValid
      ? _lines.lineAt(min(_value.selection.extentOffset, _value.text.length))
      : 0;

  @override
  bool get wantKeepAlive => _focused;

  @override
  Listenable get ink => _ink;

  @override
  Color get selectionColor => context.ws.selected;

  @override
  Color get caretColor => context.ws.accent;

  @override
  ViewportOffset? get sideways => _sideways;

  @override
  void hovered(Object tag, bool over) => widget.onHover?.call(tag, over);

  @override
  void initState() {
    super.initState();
    _heights = LineHeights(0);
    _input = LineInput(
      read: () => _value,
      write: _typed,
      closed: () => widget.focusNode.unfocus(),
    );
    _begin();
    widget.controller.addListener(_changed);
    widget.focusNode.addListener(_focusChanged);
    if (!_focused) return;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (mounted && _focused) _focusChanged();
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _measure();
  }

  @override
  void didUpdateWidget(LineField oldWidget) {
    super.didUpdateWidget(oldWidget);
    _built.clear();
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_changed);
      widget.controller.addListener(_changed);
      _ownHistory?.clear();
      final before = _value.text;
      _begin();
      _input.sync(
        changeBetween(before, _value.text, _value.selection.extentOffset),
      );
    }
    if (oldWidget.history != widget.history) {
      oldWidget.history?.seal();
      history.open(_value.text);
    }
    if (oldWidget.focusNode != widget.focusNode) {
      oldWidget.focusNode.removeListener(_focusChanged);
      widget.focusNode.addListener(_focusChanged);
      _focusChanged();
    }
    if (oldWidget.wrap != widget.wrap) _resetHeights();
    if (oldWidget.style != widget.style) _measure();
    if (oldWidget.readOnly != widget.readOnly) {
      _input.configure(_configuration);
    }
    _ink.tick();
  }

  @override
  void dispose() {
    widget.controller.removeListener(_changed);
    widget.focusNode.removeListener(_focusChanged);
    _input.detach();
    _blinking?.cancel();
    _stopEdges();
    if (_menu.isShown) _menu.remove();
    _ownScroll.dispose();
    _ownSideways.dispose();
    history.seal();
    _ink.dispose();
    super.dispose();
  }

  void _begin() {
    _value = widget.controller.value;
    history.open(_value.text);
    _lines = Lines(_value.text, prose: widget.prose);
    _ids = List.generate(_lines.count, (_) => _nextId++);
    _indexes.clear();
    _built.clear();
    _heights.reset(_lines.count, _guess);
    _goal = null;
    _wide.clear();
    _input.window = widget.inputWindow;
    widget.onLines?.call(_lines, null);
  }

  void _resetHeights() {
    _wide.clear();
    _heights.reset(_lines.count, _guess);
  }

  void _measure() {
    final before = (_style, _lineHeight, _charWidth);
    _style = Theme.of(context).textTheme.bodyLarge!.merge(widget.style);
    final painter = TextPainter(
      text: TextSpan(text: '0', style: _style),
      textDirection: TextDirection.ltr,
      textScaler: MediaQuery.textScalerOf(context),
      strutStyle: StrutStyle.fromTextStyle(_style, forceStrutHeight: true),
    )..layout();
    _lineHeight = painter.height;
    _charWidth = painter.width;
    painter.dispose();
    _built.clear();
    if (_lineHeight != before.$2 ||
        _charWidth != before.$3 ||
        _style.compareTo(before.$1) == RenderComparison.layout) {
      _resetHeights();
    }
  }

  double _guess(int line) {
    if (!widget.wrap || _textWidth <= 0 || _charWidth <= 0) return _lineHeight;
    final length = _lines.endOf(line) - _lines.startOf(line);
    final rows = (length * _charWidth / _textWidth).ceil();
    return _lineHeight * max(1, rows);
  }

  void _resized(double width) {
    if (widget.wrap) _heights.reset(_lines.count, _guess);
  }

  void _changed() {
    final before = _value;
    final now = widget.controller.value;
    if (now == before) return;
    _value = now;
    TextChange? change;
    if (now.text != before.text) {
      final known = _known;
      change =
          (identical(known?.text, now.text) ? known?.change : null) ??
          changeBetween(before.text, now.text, now.selection.extentOffset);
      final splice = _lines.change(now.text, change);
      _splice(splice);
      if (!_inHistory) history.record(change, before, now);
      widget.onLines?.call(_lines, splice);
    } else if (!now.composing.isValid || now.composing.isCollapsed) {
      history.endComposition();
    }
    if (now.text != before.text || now.selection != before.selection) {
      _goal = null;
    }
    _input.sync(change);
    _hold();
    _relight();
    setState(() {});
    _ink.tick();
    _place();
    if (change != null) widget.onEdit?.call(change, before);
  }

  void _splice(LineSplice splice) {
    final (:line, :removed, :added) = splice;
    if (removed == 0 && added == 0) return;
    final gone = _ids.getRange(line + 1, line + 1 + removed).toSet();
    _ids.replaceRange(line + 1, line + 1 + removed, [
      for (var i = 0; i < added; i++) _nextId++,
    ]);
    _heights.splice(line, removed, added);
    _indexes.removeWhere((id, _) => gone.contains(id));
    _built.removeWhere((id, _) => gone.contains(id));
    _wide.removeWhere((id, _) => gone.contains(id));
    if (added != removed) {
      _indexes.updateAll(
        (_, index) => index > line ? index + added - removed : index,
      );
    }
  }

  void _hold() {
    final held = _focused ? _caretLine : null;
    final before = _heldLine;
    _heldLine = held == null ? null : _ids[held];
    if (before == _heldLine) return;
    _states[before]?.refresh();
    _states[_heldLine]?.refresh();
  }

  void _focusChanged() {
    updateKeepAlive();
    if (_focused) {
      if (!_value.selection.isValid) {
        widget.controller.selection = TextSelection.collapsed(
          offset: _value.text.length,
        );
      }
      _input.attach(_configuration);
      _place();
    } else {
      _input.detach();
      _hideMenu();
      if (_value.composing.isValid) widget.controller.clearComposing();
    }
    _hold();
    _relight();
    if (mounted) setState(() {});
    _ink.tick();
  }

  TextInputConfiguration get _configuration => TextInputConfiguration(
    viewId: View.of(context).viewId,
    inputType: TextInputType.multiline,
    inputAction: TextInputAction.newline,
    readOnly: widget.readOnly,
    keyboardAppearance: Theme.of(context).brightness,
  );

  void _relight() {
    _blinking?.cancel();
    _blinking = null;
    _lit = true;
    if (!_focused || widget.readOnly || !_value.selection.isCollapsed) return;
    if (EditableText.debugDeterministicCursor) return;
    _blinking = Timer.periodic(_blink, (_) {
      _lit = !_lit;
      _ink.tick();
    });
  }

  void _typed(TextEditingValue next, TextChange? change) {
    if (widget.readOnly) {
      if (change != null) return;
      next = _value.copyWith(selection: next.selection);
    }
    _write(next, change, SelectionChangedCause.keyboard);
  }

  void _write(
    TextEditingValue next,
    TextChange? change,
    SelectionChangedCause? cause, {
    bool asIs = false,
  }) {
    final before = _value;
    var formatted = next;
    if (!asIs &&
        (next.text != before.text ||
            before.composing.isValid && !next.composing.isValid)) {
      for (final formatter in widget.inputFormatters) {
        formatted = formatter.formatEditUpdate(before, formatted);
      }
    }
    _known = (text: next.text, change: change);
    try {
      widget.controller.value = formatted;
    } finally {
      _known = null;
    }
    if (_value.text != before.text) widget.onChanged?.call(_value.text);
    if (cause != SelectionChangedCause.drag) revealCaret();
  }

  void userUpdate(
    TextEditingValue next,
    SelectionChangedCause? cause, {
    bool asIs = false,
  }) {
    if (widget.readOnly && next.text != _value.text) return;
    _hideMenu();
    _write(next, null, cause, asIs: asIs);
  }

  void replace(TextRange range, String inserted, SelectionChangedCause? cause) {
    if (widget.readOnly) return;
    _hideMenu();
    final text = _value.text;
    _write(
      TextEditingValue(
        text: text.replaceRange(range.start, range.end, inserted),
        selection: TextSelection.collapsed(
          offset: range.start + inserted.length,
        ),
      ),
      (
        start: range.start,
        removed: text.substring(range.start, range.end),
        inserted: inserted,
      ),
      cause,
    );
  }

  void select(TextSelection selection, SelectionChangedCause? cause) =>
      _write(_value.copyWith(selection: selection), null, cause);

  LineLook _lookOf(int line) =>
      widget.look?.call(line, _lines) ?? const LineLook();

  LineMap _mapOf(int line) {
    final map = _texts[_ids[line]]?.map;
    final text = _lines.shown(line);
    return map != null && map.text == text ? map : LineMap(_lookOf(line), text);
  }

  bool get _whole => widget.height == LineHeight.whole;

  double _pixels() =>
      !_whole && _scroll.hasClients && _scroll.position.hasPixels
      ? _scroll.position.pixels
      : 0;

  RenderBox? get _box {
    final box = _view.currentContext?.findRenderObject();
    return box is RenderBox && box.hasSize ? box : null;
  }

  Matrix4? _intoLine(int line) {
    final text = _texts[_ids[line]];
    final root = _states[_ids[line]]?.root;
    if (text == null || !text.laid || root == null || !root.hasSize) {
      return null;
    }
    return text.getTransformTo(root);
  }

  double get _textLeft {
    for (final MapEntry(key: id, value: text) in _texts.entries) {
      final root = _states[id]?.root;
      if (root != null && root.hasSize && text.hasSize) {
        return widget.padding.left +
            MatrixUtils.transformPoint(
              text.getTransformTo(root),
              Offset.zero,
            ).dx;
      }
    }
    return widget.padding.left;
  }

  Offset _corner(int line) => Offset(
    widget.padding.left,
    widget.padding.top + _heights.top(line) - _pixels(),
  );

  Rect? _localRect(int offset, [TextAffinity? affinity]) {
    final line = _lines.lineAt(offset);
    final into = _intoLine(line);
    if (into == null) return null;
    return MatrixUtils.transformRect(
      into,
      _texts[_ids[line]]!.caretRect(
        offset - _lines.startOf(line),
        affinity ?? TextAffinity.downstream,
      ),
    ).shift(_corner(line));
  }

  Rect? get caretRect {
    final TextSelection(:isValid, :extentOffset, :affinity) = _value.selection;
    final box = _box;
    if (!isValid || box == null) return null;
    return rectAt(extentOffset, affinity) ??
        MatrixUtils.transformRect(
          box.getTransformTo(null),
          _guessed(_lines.lineAt(extentOffset)),
        );
  }

  Rect _guessed(int line) => _corner(line) & Size(1, _lineHeight);

  Rect? rectAt(int offset, [TextAffinity? affinity]) {
    final rect = _localRect(offset, affinity);
    final box = _box;
    if (rect == null || box == null) return null;
    return MatrixUtils.transformRect(box.getTransformTo(null), rect);
  }

  Rect? rectOf(TextRange range) {
    final line = _lines.lineAt(range.start);
    final text = _texts[_ids[line]];
    if (text == null || !text.laid) return null;
    final start = _lines.startOf(line);
    final boxes = text.boxes(range.start - start, range.end - start);
    if (boxes.isEmpty) return null;
    return MatrixUtils.transformRect(
      text.getTransformTo(null),
      boxes.reduce((a, b) => a.expandToInclude(b)),
    );
  }

  Object? _tagAt(Offset global) {
    final box = _box;
    if (box == null) return null;
    final y = box.globalToLocal(global).dy - widget.padding.top + _pixels();
    final text = _texts[_ids[_heights.at(max(0, y))]];
    return text == null || !text.laid
        ? null
        : text.tagAt(text.globalToLocal(global));
  }

  Rect rectOfLines(int first, int last) {
    final top = _corner(first).dy;
    return Rect.fromLTRB(
      0,
      top,
      _box?.size.width ?? 0,
      top + _heights.top(last + 1) - _heights.top(first),
    );
  }

  int offsetAt(Offset global) => _positionAt(global)?.offset ?? 0;

  TextPosition? _positionAt(Offset global) {
    final box = _box;
    if (box == null) return null;
    final local = box.globalToLocal(global);
    final y = local.dy - widget.padding.top + _pixels();
    var line = _heights.at(max(0, y));
    if (!_mapOf(line).caret) {
      line = _neighbor(line, true) ?? _neighbor(line, false) ?? line;
    }
    return _positionIn(line, local);
  }

  TextPosition _positionIn(int line, Offset local) {
    final start = _lines.startOf(line);
    final into = _intoLine(line);
    if (into == null) {
      return TextPosition(offset: start + _columnAt(line, local.dx));
    }
    final at = MatrixUtils.transformPoint(
      Matrix4.inverted(into),
      local - _corner(line),
    );
    final found = _texts[_ids[line]]!.positionAt(at);
    return TextPosition(offset: start + found.offset, affinity: found.affinity);
  }

  int _columnAt(int line, double x) {
    final map = _mapOf(line);
    final painter =
        TextPainter(
          text: TextSpan(text: map.plain, style: _style),
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
        )..layout(
          maxWidth: widget.wrap && _textWidth > 0
              ? _textWidth
              : double.infinity,
        );
    final at = painter.getPositionForOffset(Offset(x - _textLeft, 0)).offset;
    painter.dispose();
    return map.toColumn(at);
  }

  int? _neighbor(int line, bool forward) {
    final step = forward ? 1 : -1;
    for (var at = line + step; at >= 0 && at < _lines.count; at += step) {
      if (_mapOf(at).caret) return at;
    }
    return null;
  }

  bool caretOnEdgeLine({required bool first}) =>
      _value.selection.isCollapsed && extentOnEdgeLine(first: first);

  bool extentOnEdgeLine({required bool first}) =>
      _value.selection.isValid &&
      _vertical(_value.selection.extent, !first) == null;

  _Goal _goalFrom(TextPosition from) {
    if (_goal case final goal? when goal.at.offset == from.offset) return goal;
    final x = _localRect(from.offset, from.affinity)?.left ?? _textLeft;
    return (x: x, at: from);
  }

  TextPosition? _vertical(TextPosition caret, bool forward) {
    final (:x, at: from) = _goalFrom(caret);
    final line = _lines.lineAt(from.offset);
    final into = _intoLine(line);
    if (into == null) {
      final next = _neighbor(line, forward);
      if (next == null) return null;
      final column = min(
        from.offset - _lines.startOf(line),
        _lines.shown(next).length,
      );
      return TextPosition(offset: _lines.startOf(next) + column);
    }
    final text = _texts[_ids[line]]!;
    final start = _lines.startOf(line);
    final rect = text.caretRect(from.offset - start, from.affinity);
    final left =
        widget.padding.left + MatrixUtils.transformPoint(into, Offset.zero).dx;
    final step = _lineHeight / 4 * (forward ? 1 : -1);
    for (
      var y = rect.center.dy + step;
      y > 0 && y < text.size.height;
      y += step
    ) {
      final at = text.positionAt(Offset(x - left, y));
      final found = text.caretRect(at.offset, at.affinity).center.dy;
      if (forward ? found > rect.bottom : found < rect.top) {
        return TextPosition(offset: start + at.offset, affinity: at.affinity);
      }
    }
    final next = _neighbor(line, forward);
    if (next == null) return null;
    final landing = _intoLine(next);
    if (landing == null) {
      return TextPosition(offset: _lines.startOf(next) + _columnAt(next, x));
    }
    final target = _texts[_ids[next]]!;
    final corner = MatrixUtils.transformPoint(landing, Offset.zero);
    final at = target.positionAt(
      Offset(
        x - widget.padding.left - corner.dx,
        forward ? 0 : target.size.height,
      ),
    );
    return TextPosition(
      offset: _lines.startOf(next) + at.offset,
      affinity: at.affinity,
    );
  }

  TextPosition _page(TextPosition caret, bool forward) {
    final (:x, at: from) = _goalFrom(caret);
    final rect = _localRect(from.offset, from.affinity);
    final height = _box?.size.height ?? 0;
    final top = rect?.center.dy ?? _corner(_lines.lineAt(from.offset)).dy;
    final y = top + max(height - _lineHeight, _lineHeight) * (forward ? 1 : -1);
    final content = y - widget.padding.top + _pixels();
    if (content < 0) return const TextPosition(offset: 0);
    if (content >= _heights.total) {
      return TextPosition(offset: _value.text.length);
    }
    var line = _heights.at(content);
    if (!_mapOf(line).caret) line = _neighbor(line, forward) ?? line;
    return _positionIn(line, Offset(x, y));
  }

  TextPosition _lineEdge(TextPosition from, bool forward) {
    final line = _lines.lineAt(from.offset);
    final start = _lines.startOf(line);
    final map = _mapOf(line);
    final text = _texts[_ids[line]];
    if (text == null || !text.laid || !text.wrap) {
      return TextPosition(
        offset:
            start + (forward ? map.text.length : map.snapped(0, forward: true)),
      );
    }
    final caret = text.caretRect(from.offset - start, from.affinity);
    final end = forward == (text.paragraph.textDirection == TextDirection.ltr);
    final width = text.paragraph.size.width;
    final at = text.positionAt(
      Offset(end ? width * 2 : -width, caret.center.dy),
    );
    return TextPosition(offset: start + at.offset, affinity: at.affinity);
  }

  int _step(
    int offset,
    bool forward,
    TextBoundary Function(int line) boundary,
  ) {
    final line = _lines.lineAt(offset);
    final column = min(
      offset - _lines.startOf(line),
      _lines.shown(line).length,
    );
    final map = _mapOf(line);
    final found = forward
        ? column >= map.text.length
              ? null
              : boundary(line).getTrailingTextBoundaryAt(column)
        : column <= min(map.lead, map.text.length)
        ? null
        : boundary(line).getLeadingTextBoundaryAt(column - 1);
    if (found != null) {
      final snapped = map.snapped(
        found.clamp(0, map.text.length),
        forward: forward,
      );
      if (snapped != column) return _lines.startOf(line) + snapped;
    }
    final next = _neighbor(line, forward);
    if (next == null) {
      return _lines.startOf(line) +
          (forward ? map.text.length : map.snapped(0, forward: true));
    }
    final text = _mapOf(next);
    return _lines.startOf(next) +
        (forward ? text.snapped(0, forward: true) : text.text.length);
  }

  int _character(int offset, bool forward) =>
      _step(offset, forward, (line) => CharacterBoundary(_lines.shown(line)));

  int _aroundCharacter(int offset, bool forward) {
    final line = _lines.lineAt(offset);
    final column = offset - _lines.startOf(line);
    final text = _lines.shown(line);
    if (column == 0 || column >= text.length) return offset;
    final characters = CharacterBoundary(text);
    final found = forward
        ? characters.getTrailingTextBoundaryAt(column - 1)
        : characters.getLeadingTextBoundaryAt(column);
    return offset - column + found!;
  }

  int _word(int offset, bool forward) {
    final painter = TextPainter(textDirection: Directionality.of(context));
    try {
      return _step(offset, forward, (line) {
        painter
          ..text = TextSpan(text: _lines.shown(line))
          ..layout();
        return painter.wordBoundaries.moveByWordBoundary;
      });
    } finally {
      painter.dispose();
    }
  }

  int _paragraph(int offset, bool forward) {
    final line = _lines.lineAt(offset);
    final start = _lines.startOf(line);
    final map = _mapOf(line);
    final first = start + map.snapped(0, forward: true);
    if (!forward && offset > first) return first;
    final next = _neighbor(line, forward);
    if (next == null) return forward ? start + map.text.length : first;
    return _lines.startOf(next) + _mapOf(next).snapped(0, forward: true);
  }

  int _end(bool forward) {
    var line = forward ? _lines.count - 1 : 0;
    if (!_mapOf(line).caret) line = _neighbor(line, !forward) ?? line;
    final map = _mapOf(line);
    return _lines.startOf(line) +
        (forward ? map.text.length : map.snapped(0, forward: true));
  }

  TextRange wordAt(TextPosition at) {
    final line = _lines.lineAt(at.offset);
    final start = _lines.startOf(line);
    final text = _texts[_ids[line]];
    if (text == null || !text.laid) return TextRange.collapsed(at.offset);
    final word = text.wordAt(at.offset - start, at.affinity);
    return TextRange(start: start + word.start, end: start + word.end);
  }

  void revealCaret() {
    if (_value.selection.isValid) {
      reveal(TextRange.collapsed(_value.selection.extentOffset));
    }
  }

  void reveal(TextRange range, {double? alignment}) =>
      _reveal(range, alignment, 4);

  void _reveal(TextRange range, double? alignment, int tries) {
    SchedulerBinding.instance.addPostFrameCallback((_) {
      if (!mounted || range.end > _value.text.length) return;
      final line = _lines.lineAt(range.start);
      final rect = _heights.measured(line)
          ? _localRect(range.start, _value.selection.affinity)
          : null;
      if (_whole) {
        _box?.showOnScreen(rect: rect ?? _guessed(line));
        if (rect != null) return _revealSideways(rect);
        if (tries > 0) _reveal(range, alignment, tries - 1);
        return;
      }
      if (!_scroll.hasClients) return;
      final position = _scroll.position;
      if (!position.hasContentDimensions) return;
      final top = rect == null
          ? widget.padding.top + _heights.top(line)
          : rect.top + position.pixels;
      final height = rect?.height ?? _lineHeight;
      final view = position.viewportDimension;
      final target = alignment != null
          ? top - (view - height) * alignment
          : top - widget.padding.top < position.pixels
          ? top - widget.padding.top
          : top + height + widget.padding.bottom > position.pixels + view
          ? top + height + widget.padding.bottom - view
          : position.pixels;
      final to = clampDouble(
        target,
        position.minScrollExtent,
        position.maxScrollExtent,
      );
      if ((to - position.pixels).abs() > 0.5) {
        position.jumpTo(to);
        if (tries > 0) _reveal(range, alignment, tries - 1);
        return;
      }
      if (rect == null) {
        if (tries > 0) _reveal(range, alignment, tries - 1);
        return;
      }
      _revealSideways(rect);
      final box = _box;
      box?.showOnScreen(rect: rect.intersect(Offset.zero & box.size));
    });
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  void _revealSideways(Rect rect) {
    if (widget.wrap || !_across.hasClients) return;
    final position = _across.position;
    final left = rect.left - _textLeft;
    final to = left < 0
        ? position.pixels + left - _charWidth * 4
        : left + rect.width > _textWidth
        ? position.pixels + left + rect.width - _textWidth + _charWidth * 4
        : position.pixels;
    if (to != position.pixels) {
      position.jumpTo(
        clampDouble(to, position.minScrollExtent, position.maxScrollExtent),
      );
    }
  }

  void _place() {
    if (_placing || !_input.open) return;
    _placing = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _placing = false;
      final box = _box;
      if (!mounted || box == null || !_input.open) return;
      final selection = _value.selection;
      final caret = selection.isValid
          ? _localRect(selection.extentOffset, selection.affinity)
          : null;
      final composing = _value.composing.isValid
          ? _localRect(_value.composing.start)
          : null;
      final at = caret ?? Rect.fromLTWH(_textLeft, 0, 2, _lineHeight);
      _input.place(
        size: box.size,
        transform: box.getTransformTo(null),
        caret: at,
        composing: composing == null ? at : composing.expandToInclude(at),
      );
    });
  }

  @override
  LineInk inkOf(int id) {
    final line = _indexes[id];
    if (line == null || line >= _lines.count || _ids[line] != id) {
      return const LineInk();
    }
    final start = _lines.startOf(line);
    final end = start + _lines.shown(line).length;
    int column(int offset) => offset.clamp(start, end) - start;
    final TextEditingValue(:selection, :composing) = _value;
    final selected =
        selection.isValid &&
        !selection.isCollapsed &&
        selection.start <= end &&
        selection.end >= start;
    final caret =
        _focused &&
        _lit &&
        !widget.readOnly &&
        selection.isValid &&
        selection.isCollapsed &&
        _ids[_caretLine] == id;
    return LineInk(
      from: selected ? column(selection.start) : 0,
      to: selected ? column(selection.end) : 0,
      through: selected && line + 1 < _lines.count && selection.end > end,
      caret: caret ? column(selection.extentOffset) : null,
      affinity: selection.affinity,
      composing:
          composing.isValid &&
              !composing.isCollapsed &&
              composing.start <= end &&
              composing.end >= start
          ? TextRange(
              start: column(composing.start),
              end: column(composing.end),
            )
          : TextRange.empty,
      marks: [
        for (final mark in _marksIn(start, end))
          (
            TextRange(
              start: column(mark.range.start),
              end: column(mark.range.end),
            ),
            mark.color,
            mark.wave,
          ),
      ],
    );
  }

  Iterable<LineMark> _marksIn(int start, int end) sync* {
    final marks = widget.marks;
    var low = 0;
    var high = marks.length;
    while (low < high) {
      final middle = (low + high) >> 1;
      marks[middle].range.end < start ? low = middle + 1 : high = middle;
    }
    for (var at = low; at < marks.length; at++) {
      if (marks[at].range.start > end) return;
      yield marks[at];
    }
  }

  @override
  void added(RenderLineText text) => _texts[text.id] = text;

  @override
  void removed(RenderLineText text) {
    if (_texts[text.id] == text) _texts.remove(text.id);
  }

  @override
  void laidOut(RenderLineText text) {
    linesLaidOut++;
    _textWidth = text.size.width;
    final width = text.paragraph.size.width;
    final wide = !text.wrap && width > _textWidth ? width : null;
    if (wide != _wide[text.id]) {
      wide == null ? _wide.remove(text.id) : _wide[text.id] = wide;
      SchedulerBinding.instance.addPostFrameCallback((_) => _sizeAcross());
    }
  }

  void _follow(ViewportOffset? sideways) {
    if (sideways == _sideways) return;
    _sideways?.removeListener(_ink.tick);
    _sideways = sideways?..addListener(_ink.tick);
  }

  void _sizeAcross() {
    if (!mounted) return;
    final sideways = _sideways;
    if (sideways == null || _textWidth <= 0) return;
    final widest = _wide.values.fold(_lines.longest * _charWidth, max);
    sideways
      ..applyViewportDimension(_textWidth)
      ..applyContentDimensions(
        0,
        max(0, widest + RenderLineText.caretWidth - _textWidth),
      );
  }

  void hideMenu() => _hideMenu();

  void _hideMenu() {
    if (_menu.isShown) _menu.remove();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return _LineFieldView(this);
  }
}

class _Tick extends ChangeNotifier {
  void tick() => notifyListeners();
}
