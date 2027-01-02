part of 'line_field.dart';

typedef _Target = TextPosition Function(TextPosition from, bool forward);

extension on LineFieldState {
  Map<Type, Action<Intent>> get _actions {
    Action<T> own<T extends Intent>(
      void Function(T intent) invoke, [
      bool Function()? enabled,
    ]) => .overridable(
      defaultAction: _LineAction<T>(invoke, enabled),
      context: context,
    );

    bool selected() => _value.selection.isValid;
    bool writable() => !widget.readOnly && selected();
    TextPosition character(TextPosition from, bool forward) =>
        TextPosition(offset: _character(from.offset, forward));
    TextPosition word(TextPosition from, bool forward) =>
        TextPosition(offset: _word(from.offset, forward));
    TextPosition paragraph(TextPosition from, bool forward) =>
        TextPosition(offset: _paragraph(from.offset, forward));
    TextPosition end(TextPosition from, bool forward) =>
        TextPosition(offset: _end(forward));
    TextPosition vertical(TextPosition from, bool forward) =>
        _vertical(from, forward) ?? TextPosition(offset: _end(forward));

    Action<T> move<T extends DirectionalCaretMovementIntent>(
      _Target target, {
      bool characters = false,
      bool expand = false,
      bool toExtent = false,
      bool keepsGoal = false,
    }) => own<T>((intent) {
      final goal = keepsGoal ? _goalFrom(_value.selection.extent) : null;
      final (selection, to) = _moved(
        intent,
        target,
        characters: characters,
        expand: expand,
        toExtent: toExtent,
      );
      select(selection, .keyboard);
      if (goal != null) _goal = (x: goal.x, at: to);
    }, selected);

    Action<T> delete<T extends DirectionalTextEditingIntent>(
      _Target target, {
      bool characters = false,
    }) => own<T>((intent) {
      final selection = _value.selection;
      if (!selection.isCollapsed) {
        return replace(
          TextRange(
            start: _aroundCharacter(selection.start, false),
            end: _aroundCharacter(selection.end, true),
          ),
          '',
          .keyboard,
        );
      }
      final from = selection.extentOffset;
      final to = target(selection.extent, intent.forward).offset;
      if (from == to) {
        final start = _lines.startOf(_lines.lineAt(from));
        if (!characters || intent.forward || from == start) return;
        return replace(TextRange(start: start, end: from), '', .keyboard);
      }
      replace(
        TextRange(start: min(from, to), end: max(from, to)),
        '',
        .keyboard,
      );
    }, writable);

    return {
      DoNothingAndStopPropagationTextIntent: DoNothingAction(
        consumesKey: false,
      ),
      DirectionalFocusIntent: DirectionalFocusAction.forTextField(),
      DismissIntent: _LineAction<DismissIntent>(
        (_) => _hideMenu(),
        () => _menu.isShown,
      ),
      EditableTextTapOutsideIntent: own<EditableTextTapOutsideIntent>((intent) {
        if (intent.pointerDownEvent.kind != .touch ||
            defaultTargetPlatform != .iOS &&
                defaultTargetPlatform != .android) {
          intent.focusNode.unfocus();
        }
      }),
      ReplaceTextIntent: own<ReplaceTextIntent>(
        (intent) => replace(
          intent.replacementRange,
          intent.replacementText,
          intent.cause,
        ),
        () => !widget.readOnly,
      ),
      UpdateSelectionIntent: own<UpdateSelectionIntent>(
        (intent) => select(intent.newSelection, intent.cause),
      ),
      DeleteCharacterIntent: delete<DeleteCharacterIntent>(
        character,
        characters: true,
      ),
      DeleteToNextWordBoundaryIntent: delete<DeleteToNextWordBoundaryIntent>(
        word,
      ),
      DeleteToLineBreakIntent: delete<DeleteToLineBreakIntent>(_lineEdge),
      ExtendSelectionByCharacterIntent: move<ExtendSelectionByCharacterIntent>(
        character,
        characters: true,
      ),
      ExtendSelectionToNextWordBoundaryIntent:
          move<ExtendSelectionToNextWordBoundaryIntent>(word),
      ExtendSelectionToNextWordBoundaryOrCaretLocationIntent:
          move<ExtendSelectionToNextWordBoundaryOrCaretLocationIntent>(word),
      ExtendSelectionToNextParagraphBoundaryIntent:
          move<ExtendSelectionToNextParagraphBoundaryIntent>(paragraph),
      ExtendSelectionToNextParagraphBoundaryOrCaretLocationIntent:
          move<ExtendSelectionToNextParagraphBoundaryOrCaretLocationIntent>(
            paragraph,
          ),
      ExtendSelectionToLineBreakIntent: move<ExtendSelectionToLineBreakIntent>(
        _lineEdge,
      ),
      ExtendSelectionVerticallyToAdjacentLineIntent:
          move<ExtendSelectionVerticallyToAdjacentLineIntent>(
            vertical,
            keepsGoal: true,
          ),
      ExtendSelectionVerticallyToAdjacentPageIntent:
          move<ExtendSelectionVerticallyToAdjacentPageIntent>(
            _page,
            keepsGoal: true,
          ),
      ExtendSelectionToDocumentBoundaryIntent:
          move<ExtendSelectionToDocumentBoundaryIntent>(end),
      ExpandSelectionToLineBreakIntent: move<ExpandSelectionToLineBreakIntent>(
        _lineEdge,
        expand: true,
      ),
      ExpandSelectionToDocumentBoundaryIntent:
          move<ExpandSelectionToDocumentBoundaryIntent>(
            end,
            expand: true,
            toExtent: true,
          ),
      ScrollToDocumentBoundaryIntent: own<ScrollToDocumentBoundaryIntent>(
        (intent) => reveal(.collapsed(_end(intent.forward))),
      ),
      SelectAllTextIntent: own<SelectAllTextIntent>(
        (intent) => select(
          TextSelection(baseOffset: 0, extentOffset: _value.text.length),
          intent.cause,
        ),
      ),
      CopySelectionTextIntent: own<CopySelectionTextIntent>(
        (intent) => _copy(intent.cause, cut: intent.collapseSelection),
        selected,
      ),
      PasteTextIntent: own<PasteTextIntent>(
        (intent) => paste(intent.cause),
        writable,
      ),
      TransposeCharactersIntent: own<TransposeCharactersIntent>(
        (_) => _transpose(),
        writable,
      ),
      UndoTextIntent: own<UndoTextIntent>(
        (_) => undo(),
        () => !widget.readOnly && history.canUndo,
      ),
      RedoTextIntent: own<RedoTextIntent>(
        (_) => redo(),
        () => !widget.readOnly && history.canRedo,
      ),
    };
  }

  (TextSelection, TextPosition) _moved(
    DirectionalCaretMovementIntent intent,
    _Target target, {
    required bool characters,
    required bool expand,
    required bool toExtent,
  }) {
    final selection = _value.selection;
    if (characters && intent.collapseSelection && !selection.isCollapsed) {
      final to = TextPosition(
        offset: intent.forward ? selection.end : selection.start,
      );
      return (.fromPosition(to), to);
    }
    final base = selection.baseOffset;
    final fromBase =
        expand &&
        (intent.forward
            ? base > selection.extentOffset
            : base < selection.extentOffset);
    final to = target(
      fromBase ? selection.base : selection.extent,
      intent.forward,
    );
    final reversed =
        intent.collapseAtReversal &&
        (base - selection.extentOffset) * (base - to.offset) < 0;
    return (
      intent.collapseSelection
          ? .fromPosition(to)
          : reversed
          ? .fromPosition(selection.base)
          : expand
          ? selection.expandTo(to, toExtent || selection.isCollapsed)
          : selection.extendTo(to),
      to,
    );
  }

  void _transpose() {
    final TextEditingValue(:text, :selection) = _value;
    if (!selection.isCollapsed || text.characters.length < 2) return;
    final at = selection.baseOffset;
    if (at == 0) return;
    final end = at == text.length ? at : _character(at, true);
    final middle = _character(end, false);
    final start = _character(middle, false);
    if (start == middle) return;
    replace(
      TextRange(start: start, end: end),
      text.substring(middle, end) + text.substring(start, middle),
      .keyboard,
    );
  }
}

class _LineAction<T extends Intent>(
  final void Function(T intent) _invoke,
  final bool Function()? _enabled,
) extends Action<T> {
  @override
  bool get isActionEnabled => _enabled?.call() ?? true;

  @override
  void invoke(T intent) => _invoke(intent);
}

class const _LineSurface(final LineFieldState field) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Actions(
    actions: field._actions,
    child: Focus(
      focusNode: field.widget.focusNode,
      includeSemantics: false,
      child: MouseRegion(
        cursor: SystemMouseCursors.text,
        child: TextSelectionGestureDetector(
          behavior: .opaque,
          onTapTrackStart: () {},
          onTapTrackReset: () {},
          onTapDown: field._tapDown,
          onDoubleTapDown: field._doubleTapDown,
          onTripleTapDown: field._tripleTapDown,
          onSecondaryTapDown: (details) =>
              field._secondaryTapDown(details.globalPosition),
          onSecondaryTap: field._showMenu,
          onSingleTapUp: (details) => field._tapUp(details.globalPosition),
          onSingleLongTapStart: (details) {
            field._secondaryTapDown(details.globalPosition);
            field._showMenu();
          },
          onDragSelectionStart: field._dragStart,
          onDragSelectionUpdate: field._dragUpdate,
          onDragSelectionEnd: (_) => field._dragEnd(),
          child: _LineSemantics(field),
        ),
      ),
    ),
  );
}

extension LineFieldEditing on LineFieldState {
  void undo() => _historic(history.undo(_value.text));

  void redo() => _historic(history.redo(_value.text));

  void _historic(TextEditingValue? value) {
    if (value == null) return;
    _inHistory = true;
    try {
      widget.controller.value = value;
    } finally {
      _inHistory = false;
    }
    widget.onChanged?.call(_value.text);
    revealCaret();
  }

  void _copy(SelectionChangedCause cause, {required bool cut}) {
    final selection = _value.selection;
    if (selection.isCollapsed) return;
    unawaited(
      Clipboard.setData(ClipboardData(text: selection.textInside(_value.text))),
    );
    if (cut) history.single(() => replace(selection, '', cause));
    _hideMenu();
  }

  Future<void> paste(SelectionChangedCause cause) async {
    final at = _value;
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final text = data?.text;
    if (text == null || !mounted || _value != at || !at.selection.isValid) {
      return;
    }
    history.single(() => replace(_value.selection, text, cause));
  }

  List<ContextMenuButtonItem> get menuItems {
    final empty = _value.selection.isCollapsed;
    final writable = !widget.readOnly;
    void run(Intent intent) {
      _hideMenu();
      _invoke(intent);
    }

    const cause = SelectionChangedCause.toolbar;
    return EditableText.getEditableButtonItems(
      clipboardStatus: .pasteable,
      onCut: writable && !empty
          ? () => run(const CopySelectionTextIntent.cut(cause))
          : null,
      onCopy: empty ? null : () => run(CopySelectionTextIntent.copy),
      onPaste: writable ? () => run(const PasteTextIntent(cause)) : null,
      onSelectAll: _value.text.isEmpty
          ? null
          : () => run(const SelectAllTextIntent(cause)),
      onLookUp: null,
      onSearchWeb: null,
      onShare: null,
      onLiveTextInput: null,
    );
  }

  void _invoke(Intent intent) {
    if (widget.focusNode.context case final context?) {
      Actions.invoke(context, intent);
    }
  }

  void _showMenu() {
    if (widget.onMenu case final show?) return show(_menuAt);
    showMenu(_menuAt);
  }

  void showMenu(Offset at, [List<ContextMenuButtonItem> extra = const []]) {
    if (menuItems.isEmpty && extra.isEmpty) return;
    _menu.show(
      context: context,
      contextMenuBuilder: (_) => TextFieldTapRegion(
        child: AdaptiveTextSelectionToolbar.buttonItems(
          anchors: TextSelectionToolbarAnchors(primaryAnchor: at),
          buttonItems: [...extra, ...menuItems],
        ),
      ),
    );
  }

  void _secondaryTapDown(Offset global) {
    _hideMenu();
    _menuAt = global;
    widget.focusNode.requestFocus();
    final at = _positionAt(global);
    if (at == null) return;
    final selection = _value.selection;
    if (selection.isValid &&
        !selection.isCollapsed &&
        selection.start <= at.offset &&
        at.offset <= selection.end) {
      return;
    }
    final word = wordAt(at);
    select(TextSelection(baseOffset: word.start, extentOffset: word.end), .tap);
  }

  void _tapDown(TapDragDownDetails details) {
    _hideMenu();
    widget.focusNode.requestFocus();
    _dragTaps = details.consecutiveTapCount;
    if (_dragTaps > 1) return;
    final at = _positionAt(details.globalPosition);
    if (at == null) return;
    final selection = _value.selection;
    select(
      HardwareKeyboard.instance.isShiftPressed && selection.isValid
          ? selection.extendTo(at)
          : .fromPosition(at),
      .tap,
    );
  }

  void _tapUp(Offset global) {
    final tapped = widget.onTag;
    if (tapped == null || !_value.selection.isCollapsed) return;
    if (_tagAt(global) case final tag?) tapped(tag);
  }

  TextRange _unitAt(TextPosition at) {
    if (_dragTaps == 2) return wordAt(at);
    final line = _lines.lineAt(at.offset);
    return TextRange(
      start: _lines.startOf(line) + _mapOf(line).snapped(0, forward: true),
      end: min(_lines.endOf(line) + 1, _value.text.length),
    );
  }

  void _doubleTapDown(TapDragDownDetails details) => _selectUnit(details, 2);

  void _tripleTapDown(TapDragDownDetails details) => _selectUnit(details, 3);

  void _selectUnit(TapDragDownDetails details, int taps) {
    _dragTaps = taps;
    final at = _positionAt(details.globalPosition);
    if (at == null) return;
    final unit = _unitAt(at);
    select(
      TextSelection(baseOffset: unit.start, extentOffset: unit.end),
      .doubleTap,
    );
  }

  void _dragStart(TapDragStartDetails details) {
    widget.focusNode.requestFocus();
    if (_dragTaps < 2 && !HardwareKeyboard.instance.isShiftPressed) {
      final at = _positionAt(details.globalPosition);
      if (at != null) {
        select(.fromPosition(at), .drag);
      }
    }
    _dragFrom = _value.selection;
    _edgeDown = _edgeOf(_scrollable.currentState);
    _edgeAcross = _edgeOf(_scrollableAcross.currentState);
    _edgeAround = _edgeOf(Scrollable.maybeOf(context, axis: .vertical));
  }

  EdgeDraggingAutoScroller? _edgeOf(ScrollableState? scrollable) =>
      scrollable == null
      ? null
      : EdgeDraggingAutoScroller(
          scrollable,
          velocityScalar: 50,
          onScrollViewScrolled: _dragOn,
        );

  void _stopEdges() {
    for (final edge in [_edgeDown, _edgeAcross, _edgeAround]) {
      edge?.stopAutoScroll();
    }
    _edgeDown = _edgeAcross = _edgeAround = null;
  }

  void _dragUpdate(TapDragUpdateDetails details) {
    _dragged = details.globalPosition;
    _dragOn();
  }

  void _dragOn() {
    final to = _dragged;
    final box = _box;
    if (to == null || box == null || !mounted) return;
    if (!(widget.onDrag?.call(to) ?? false)) _dragTo(to);
    final around = box.localToGlobal(.zero) & box.size;
    final beside = around.left + _textLeft - to.dx;
    void scroll(EdgeDraggingAutoScroller? edge, double x, double y) =>
        edge?.startAutoScrollIfNecessary(
          .fromCenter(center: Offset(x, y), width: 1, height: 1),
        );
    scroll(_edgeDown, to.dx, to.dy);
    scroll(_edgeAcross, beside > 0 ? around.left - beside : to.dx, to.dy);
    scroll(_edgeAround, to.dx, clampDouble(to.dy, around.top, around.bottom));
  }

  void _dragTo(Offset to) {
    final from = _dragFrom;
    if (from == null) return;
    final at = _positionAt(to);
    if (at == null) return;
    if (_dragTaps < 2) {
      return select(
        TextSelection(
          baseOffset: from.baseOffset,
          extentOffset: at.offset,
          affinity: at.affinity,
        ),
        .drag,
      );
    }
    final unit = _unitAt(at);
    select(
      at.offset < from.start
          ? TextSelection(baseOffset: from.end, extentOffset: unit.start)
          : TextSelection(
              baseOffset: from.start,
              extentOffset: max(unit.end, from.end),
            ),
      .drag,
    );
  }

  void _dragEnd() {
    _stopEdges();
    _dragged = null;
    _dragFrom = null;
  }
}

class SpokenText() {
  final _text = StringBuffer();
  final _labels = <(TextRange, int)>[];

  String get text => _text.toString();

  void write(String text, {int? replaces}) {
    if (replaces != null) {
      final start = _text.length;
      _labels.add((
        TextRange(start: start, end: start + text.length),
        replaces,
      ));
    }
    _text.write(text);
  }

  TextSelection map(TextSelection selection, {bool reverse = false}) {
    int offset(int at) {
      if (reverse) {
        for (final (label, width) in _labels.reversed) {
          if (at > label.start) {
            at = label.start + width + max(0, at - label.end);
          }
        }
      } else {
        for (final (label, width) in _labels) {
          final start = label.start + width;
          if (at >= start) at += label.end - start;
        }
      }
      return at;
    }

    return selection.copyWith(
      baseOffset: offset(selection.baseOffset),
      extentOffset: offset(selection.extentOffset),
    );
  }

  void _edit(LineFieldState field, String next) {
    final before = text;
    if (before == next) return;
    final selection = field._value.selection;
    if (selection.isValid) {
      final range = map(selection);
      final end = range.end + next.length - before.length;
      if (end >= range.start &&
          next.startsWith(range.textBefore(before)) &&
          next.endsWith(range.textAfter(before))) {
        field.replace(selection, next.substring(range.start, end), .keyboard);
        return;
      }
    }
    final (:start, :removed, :inserted) = changeBetween(before, next);
    final end = start + removed.length;
    final first = changeBetween(before, next, 0).start;
    for (final (label, _) in _labels) {
      if (first >= label.end || end <= label.start) continue;
      if (start > label.start ||
          first + removed.length < label.end ||
          inserted.contains(label.textInside(before))) {
        return;
      }
    }
    final range = TextSelection(baseOffset: start, extentOffset: end);
    field.replace(map(range, reverse: true), inserted, .keyboard);
  }
}

class const _LineSemantics(final LineFieldState field)
    extends LeafRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderLineSemantics(field)..direction = Directionality.of(context);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderLineSemantics renderObject,
  ) => renderObject
    ..direction = Directionality.of(context)
    ..markNeedsSemanticsUpdate();
}

class _RenderLineSemantics(final LineFieldState field) extends RenderBox {
  TextDirection direction = .ltr;

  @override
  bool get sizedByParent => true;

  @override
  Size computeDryLayout(BoxConstraints constraints) => constraints.biggest;

  @override
  bool hitTestSelf(Offset position) => true;

  void _invoke(Intent intent) => field._invoke(intent);

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    final host = field.widget;
    final value = field._value;
    final selection = value.selection;
    final spoken = host.spoken?.call();
    config
      ..isSemanticBoundary = true
      ..isTextField = true
      ..isMultiline = true
      ..isReadOnly = host.readOnly
      ..isFocused = field._focused
      ..textDirection = direction
      ..label = host.label ?? ''
      ..hint = host.semanticHint ?? (value.text.isEmpty ? host.hint ?? '' : '')
      ..value = spoken?.text ?? value.text
      ..validationResult = host.validation
      ..onTap = host.focusNode.requestFocus
      ..onFocus = host.focusNode.requestFocus;
    if (!host.readOnly) {
      config.onSetText = (text) {
        if (spoken != null && spoken._labels.isNotEmpty) {
          if (value.text == field._value.text) spoken._edit(field, text);
          return;
        }
        field.userUpdate(
          TextEditingValue(
            text: text,
            selection: .collapsed(offset: text.length),
          ),
          .keyboard,
        );
      };
    }
    if (!selection.isValid) return;
    config
      ..textSelection = spoken?.map(selection) ?? selection
      ..onSetSelection = (selection) => field.select(
        spoken?.map(selection, reverse: true) ?? selection,
        .keyboard,
      );
    if (!selection.isCollapsed) {
      config.onCopy = () => _invoke(CopySelectionTextIntent.copy);
      if (!host.readOnly) {
        config.onCut = () =>
            _invoke(const CopySelectionTextIntent.cut(.keyboard));
      }
    }
    if (!host.readOnly) {
      config.onPaste = () => _invoke(const PasteTextIntent(.keyboard));
    }
    if (selection.extentOffset > 0) {
      config
        ..onMoveCursorBackwardByCharacter = ((extend) => _invoke(
          ExtendSelectionByCharacterIntent(
            forward: false,
            collapseSelection: !extend,
          ),
        ))
        ..onMoveCursorBackwardByWord = (extend) => _invoke(
          ExtendSelectionToNextWordBoundaryIntent(
            forward: false,
            collapseSelection: !extend,
          ),
        );
    }
    if (selection.extentOffset < value.text.length) {
      config
        ..onMoveCursorForwardByCharacter = ((extend) => _invoke(
          ExtendSelectionByCharacterIntent(
            forward: true,
            collapseSelection: !extend,
          ),
        ))
        ..onMoveCursorForwardByWord = (extend) => _invoke(
          ExtendSelectionToNextWordBoundaryIntent(
            forward: true,
            collapseSelection: !extend,
          ),
        );
    }
  }
}
