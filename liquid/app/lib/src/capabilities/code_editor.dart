import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../highlight.dart';
import '../menu.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/replica.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/light_seam.dart';
import '../theme/look.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/code_block.dart';
import '../workspace/formula_text.dart' show chipMark;
import '../workspace/workspace_state.dart';
import 'check.dart';
import 'sync_report.dart';
import 'tide_fix.dart';
import 'value_chips.dart';
import 'value_slots.dart';

abstract interface class CodeDocuments {
  Future<String> codeText(String code);

  Future<void> setCodeText(String code, String text);
}

class WorkspaceCodeDocuments implements CodeDocuments {
  const WorkspaceCodeDocuments(this.workspace);

  final LiquidWorkspace workspace;

  @override
  Future<String> codeText(String code) =>
      workspace.capabilitiesCodeText(code: code);

  @override
  Future<void> setCodeText(String code, String text) =>
      workspace.capabilitiesSetCodeText(code: code, text: text);
}

const checkPause = Duration(milliseconds: 500);

const double _lane = 34;

class _EditorText extends CodeText {
  _EditorText(String language)
    : super.fromValue(TextEditingValue.empty, () => language);

  List<TextRange> errors = const [];
  TextRange? changed;
  Widget? Function(int offset)? chip;

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final base = super.buildTextSpan(
      context: context,
      style: style,
      withComposing: withComposing,
    );
    final changed = this.changed;
    if (errors.isEmpty && changed == null && !text.contains(chipMark)) {
      return base;
    }
    final ws = context.ws;
    final wavy = TextStyle(
      decoration: TextDecoration.underline,
      decorationStyle: TextDecorationStyle.wavy,
      decorationColor: ws.danger,
      decorationThickness: 1.5,
    );
    final tide = TextStyle(
      backgroundColor: ws.tideUnder,
      decoration: TextDecoration.underline,
      decorationColor: ws.tide,
      decorationThickness: 2,
    );
    var offset = 0;
    List<InlineSpan> split(String part) {
      final start = offset;
      offset += part.length;
      final cuts = <int>{0, part.length};
      for (final error in [...errors, ?changed]) {
        for (final edge in [error.start - start, error.end - start]) {
          if (edge > 0 && edge < part.length) cuts.add(edge);
        }
      }
      for (
        var at = part.indexOf(chipMark);
        at >= 0;
        at = part.indexOf(chipMark, at + 1)
      ) {
        cuts.addAll([at, at + 1]);
      }
      final sorted = cuts.toList()..sort();
      final spans = <InlineSpan>[];
      for (var i = 0; i + 1 < sorted.length; i++) {
        final from = start + sorted[i];
        final piece = part.substring(sorted[i], sorted[i + 1]);
        final shown = piece == chipMark ? chip?.call(from) : null;
        bool inside(TextRange range) => from >= range.start && from < range.end;
        final style = errors.any(inside)
            ? wavy
            : changed != null && inside(changed)
            ? tide
            : null;
        spans.add(
          shown != null
              ? WidgetSpan(alignment: PlaceholderAlignment.middle, child: shown)
              : TextSpan(text: piece, style: style),
        );
      }
      return spans;
    }

    InlineSpan rebuild(InlineSpan span) {
      if (span is! TextSpan) {
        offset++;
        return span;
      }
      return TextSpan(
        style: span.style,
        children: [
          if (span.text case final part?) ...split(part),
          for (final child in span.children ?? const <InlineSpan>[])
            rebuild(child),
        ],
      );
    }

    return rebuild(base) as TextSpan;
  }
}

final _wordChar = RegExp(r'[A-Za-z0-9_$]');

bool _word(String char) => _wordChar.hasMatch(char);

int _lineStart(String text, int line) {
  var at = 0;
  for (var seen = 1; seen < line; seen++) {
    final next = text.indexOf('\n', at);
    if (next < 0) return text.length;
    at = next + 1;
  }
  return at;
}

TextRange lineRange(String text, int number) {
  final start = _lineStart(text, number);
  final lineEnd = text.indexOf('\n', start);
  final line = text.substring(start, lineEnd < 0 ? text.length : lineEnd);
  final trimmed = line.trimLeft();
  final from = start + line.length - trimmed.length;
  return TextRange(start: from, end: from + trimmed.trimRight().length);
}

TextRange errorRange(String text, BridgeDiagnostic error) {
  final column = error.column;
  if (column == null) return lineRange(text, error.line);
  final start = _lineStart(text, error.line);
  final lineEnd = text.indexOf('\n', start);
  final end = lineEnd < 0 ? text.length : lineEnd;
  var at = (start + column - 1).clamp(start, end);
  if ((at == end || !_word(text[at])) && at > start && _word(text[at - 1])) {
    at--;
  }
  if (at >= end || !_word(text[at])) {
    return TextRange(start: at, end: math.min(at + 1, end));
  }
  var from = at;
  var to = at;
  while (from > start && _word(text[from - 1])) {
    from--;
  }
  while (to < end && _word(text[to])) {
    to++;
  }
  return TextRange(start: from, end: to);
}

int _shown(String stored, int offset) {
  var shown = offset;
  for (final slot in valueSlots(stored)) {
    if (slot.end <= offset) shown -= slot.end - slot.start - 1;
  }
  return shown;
}

class CodeEditor extends StatefulWidget {
  const CodeEditor({
    super.key,
    required this.documents,
    required this.checks,
    required this.code,
    required this.fileName,
    this.mcpServer = false,
    this.values,
    this.statusNotice,
    this.workspace,
    this.askTide,
    this.revision,
  });

  final CodeDocuments documents;
  final CodeChecks checks;
  final String code;
  final String fileName;
  final bool mcpServer;
  final ValueListenable<List<HostValueKeys>>? values;
  final void Function(String text)? statusNotice;
  final WorkspaceState? workspace;
  final AskTide? askTide;
  final Object? revision;

  @override
  State<CodeEditor> createState() => _CodeEditorState();
}

class _CodeEditorState extends State<CodeEditor> {
  late final _text = _EditorText(languageOf(widget.fileName));
  late final _focus = FocusNode(
    debugLabel: 'Capability code',
    onKeyEvent: (_, event) => _key(event),
  );
  late final _chips = ValueChipFormatter(
    onKept: (count) => widget.statusNotice?.call(keptNotice(count)),
  );
  final _chipKeys = <GlobalKey<ValueChipState>>[];
  final _popups = <OverlayPortalController>[];
  final _markers = <FocusNode>[];
  final _fix = FocusNode(debugLabel: 'Fix with Tide');
  final _keep = FocusNode(debugLabel: 'Keep Tide’s change');
  late final _review = switch (widget.workspace) {
    final state? => CodeReview(state, widget.code),
    null => null,
  };
  String? _arrived;
  final _read = ValueNotifier<_Read?>(null);

  String? _stored;
  String _last = '';
  Timer? _pause;
  int? _open;
  Future<void> _writing = Future.value();

  @override
  void initState() {
    super.initState();
    _text.chip = widget.mcpServer ? _chip : null;
    _text.addListener(_typed);
    _focus.addListener(_left);
    widget.checks.addListener(_checked);
    widget.checks.opened.addListener(_openRequested);
    _review?.addListener(_reviewed);
    _read.addListener(_showRead);
    unawaited(_reload());
  }

  @override
  void didUpdateWidget(CodeEditor old) {
    super.didUpdateWidget(old);
    if (widget.revision != old.revision && _stored != null) {
      unawaited(_reload());
    }
  }

  @override
  void dispose() {
    if (_pause?.isActive ?? false) {
      _pause!.cancel();
      unawaited(_check());
    }
    widget.checks.removeListener(_checked);
    widget.checks.opened.removeListener(_openRequested);
    _review?.removeListener(_reviewed);
    _review?.dispose();
    _read
      ..removeListener(_showRead)
      ..dispose();
    _text.dispose();
    _focus.dispose();
    _fix.dispose();
    _keep.dispose();
    for (final marker in _markers) {
      marker.dispose();
    }
    super.dispose();
  }

  void _reviewed() {
    final shown = _review?.shown?.action;
    setState(() {});
    if (shown == _arrived) return;
    _arrived = shown;
    if (shown != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _keep.requestFocus();
      });
    }
    unawaited(_reload());
  }

  Future<void> _reload() async {
    final code = widget.code;
    await _writing;
    final typed = _stored;
    final String stored;
    try {
      stored = await widget.documents.codeText(code);
    } on Object catch (error) {
      widget.statusNotice?.call('Could not open ${widget.fileName}. $error');
      return;
    }
    if (mounted) _read.value = _Read(code, typed, stored);
  }

  void _showRead() {
    final read = _read.value;
    if (read == null || read.code != widget.code) return;
    if (read.stored != _stored && read.typed == _stored) {
      final shown = widget.mcpServer ? displayOf(read.stored) : read.stored;
      final at = _stored == null ? 0 : _text.selection.baseOffset;
      _stored = read.stored;
      _last = shown;
      _text.value = TextEditingValue(
        text: shown,
        selection: TextSelection.collapsed(offset: at.clamp(0, shown.length)),
      );
      _checked();
      unawaited(_check());
    }
    setState(() {});
  }

  Future<void> _keepChange(String action) async {
    final view = View.of(context);
    final direction = Directionality.of(context);
    _focus.requestFocus();
    await widget.workspace!.keep([action]);
    if (!mounted) return;
    await _check();
    if (widget.checks.errorsOf(widget.code).isNotEmpty) return;
    await SemanticsService.sendAnnouncement(
      view,
      sentNotice(widget.fileName),
      direction,
    );
  }

  Future<void> _revertChange(String action) async {
    _focus.requestFocus();
    await widget.workspace!.revertChanges([action]);
  }

  Future<void> _fixWithTide(BridgeDiagnostic error) async {
    _closePopup();
    await widget.askTide!(
      fixRequest(widget.code, widget.fileName, _stored ?? '', error),
    );
  }

  void _typed() {
    final stored = _stored;
    if (stored == null || _text.text == _last) return;
    _last = _text.text;
    final next = widget.mcpServer ? storedOf(_last) : _last;
    if (next == stored) return;
    _stored = next;
    _writing = _writing
        .then((_) => widget.documents.setCodeText(widget.code, next))
        .catchError((Object error) {
          widget.statusNotice?.call(
            'Could not save ${widget.fileName}. $error',
          );
        });
    widget.checks.edited(widget.code);
    _pause?.cancel();
    _pause = Timer(checkPause, () => unawaited(_check()));
  }

  void _left() {
    if (_focus.hasFocus || !(_pause?.isActive ?? false)) return;
    _pause!.cancel();
    unawaited(_check());
  }

  Future<void> _check() async {
    final stored = _stored;
    if (stored == null) return;
    await widget.checks.check(
      widget.code,
      widget.fileName,
      stored,
      mcpServer: widget.mcpServer,
    );
  }

  List<BridgeDiagnostic> get _errors {
    final errors = [...widget.checks.errorsOf(widget.code)];
    errors.sort((a, b) => a.line.compareTo(b.line));
    return errors;
  }

  TextRange _rangeOf(BridgeDiagnostic error) {
    final stored = _stored ?? '';
    final range = errorRange(stored, error);
    if (!widget.mcpServer) return range;
    return TextRange(
      start: _shown(stored, range.start),
      end: _shown(stored, range.end),
    );
  }

  void _checked() {
    if (!mounted) return;
    final errors = _errors;
    while (_markers.length < errors.length) {
      _markers.add(FocusNode(debugLabel: 'Error marker'));
      _popups.add(OverlayPortalController());
    }
    if (_open != null && _open! >= errors.length) _closePopup();
    setState(() {
      final length = _text.text.length;
      _text.errors = [
        for (final range in errors.map(_rangeOf))
          TextRange(
            start: range.start.clamp(0, length),
            end: range.end.clamp(0, length),
          ),
      ];
    });
  }

  void _openRequested() {
    final request = widget.checks.opened.value;
    if (request == null || request.$1 != widget.code) return;
    _openPopup(request.$2, focusMarker: true);
  }

  void _openPopup(int index, {bool focusMarker = false}) {
    if (index >= _errors.length) return;
    if (_open != null && _open != index) _popups[_open!].hide();
    setState(() {
      _open = index;
      _popups[index].show();
    });
    if (!focusMarker) return;
    if (widget.askTide == null) {
      _markers[index].requestFocus();
    } else {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _fix.requestFocus();
      });
    }
  }

  void _closePopup({bool back = false}) {
    final open = _open;
    if (open == null) return;
    setState(() {
      _popups[open].hide();
      _open = null;
    });
    if (back) _markers[open].requestFocus();
  }

  List<ValueSlot> _chipSlots(String text) => [
    for (final slot in valueSlots(text))
      if (slot.end - slot.start == 1 && text[slot.start] == chipMark) slot,
  ];

  GlobalKey<ValueChipState> _chipKey(int ordinal) {
    while (_chipKeys.length <= ordinal) {
      _chipKeys.add(GlobalKey<ValueChipState>());
    }
    return _chipKeys[ordinal];
  }

  Widget? _chip(int offset) {
    final slots = _chipSlots(_text.text);
    final ordinal = slots.indexWhere((slot) => slot.start == offset);
    if (ordinal < 0) return null;
    final slot = slots[ordinal];
    return ValueChip(
      key: _chipKey(ordinal),
      status: chipStatus(
        widget.values?.value ?? const [],
        server: serverName(widget.fileName),
        section: slot.section,
        key: slot.key,
      ),
      server: serverName(widget.fileName),
      slot: slot,
    );
  }

  void _edit(TextEditingValue value) => _text.value = value;

  KeyEventResult _key(KeyEvent event) {
    if (event is KeyUpEvent || _stored == null) return KeyEventResult.ignored;
    final value = _text.value;
    if (!value.composing.isCollapsed) return KeyEventResult.ignored;
    final keys = HardwareKeyboard.instance;
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.f8) {
      _step(keys.isShiftPressed ? -1 : 1);
      return KeyEventResult.handled;
    }
    if (keys.isMetaPressed || keys.isControlPressed || keys.isAltPressed) {
      return KeyEventResult.ignored;
    }
    final selection = value.selection;
    if (!selection.isValid) return KeyEventResult.ignored;
    if (key == LogicalKeyboardKey.tab) {
      _edit(indentLines(value, out: keys.isShiftPressed));
      return KeyEventResult.handled;
    }
    if (keys.isShiftPressed) return KeyEventResult.ignored;
    final text = value.text;
    final at = selection.baseOffset;
    switch (key) {
      case LogicalKeyboardKey.escape:
        if (_open != null) {
          _closePopup();
        } else {
          _focus.unfocus();
        }
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        final chip = widget.mcpServer && selection.isCollapsed
            ? chipAfter(text, at)
            : null;
        if (chip == null) {
          _edit(newLine(value));
        } else {
          final ordinal = _chipSlots(text)
              .indexWhere((slot) => slot.start == chip.start);
          _chipKey(ordinal).currentState?.open();
        }
      case LogicalKeyboardKey.backspace when widget.mcpServer:
        if (selection.isCollapsed) {
          final chip = chipBefore(text, at);
          if (chip == null) return KeyEventResult.ignored;
          _text.selection = TextSelection(
            baseOffset: chip.keyStart,
            extentOffset: chip.end,
          );
        } else {
          final removed = removeEntry(value);
          if (removed == null) return KeyEventResult.ignored;
          _edit(removed);
        }
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  void _step(int by) {
    final ranges = _text.errors;
    if (ranges.isEmpty) return;
    final caret = _text.selection.baseOffset;
    final count = ranges.length;
    var index = by > 0
        ? ranges.indexWhere((range) => range.start > caret)
        : ranges.lastIndexWhere((range) => range.start < caret);
    if (index < 0) index = by > 0 ? 0 : count - 1;
    _text.selection = TextSelection.collapsed(offset: ranges[index].start);
    _openPopup(index);
  }

  double _lineHeight(BuildContext context) =>
      MediaQuery.textScalerOf(context)
          .scale(context.look.used(LookFont.code).size) *
      (WsMetrics.lhCode / WsMetrics.fsCode);

  Widget _marker(BuildContext context, int index, BridgeDiagnostic error) {
    final ws = context.ws;
    final label = 'Syntax error, line ${error.line}: ${error.message}';
    return AnchoredMenu(
      controller: _popups[index],
      onTapOutside: (_) => _closePopup(),
      menu: (context) => CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): () =>
              _closePopup(back: true),
        },
        child: _ErrorPopup(
          error: error,
          fixFocus: _fix,
          onFix: widget.askTide == null
              ? null
              : () => unawaited(_fixWithTide(error)),
        ),
      ),
      child: Semantics(
        button: true,
        label: label,
        excludeSemantics: true,
        child: FocusableActionDetector(
          focusNode: _markers[index],
          mouseCursor: SystemMouseCursors.click,
          shortcuts: const {
            SingleActivator(LogicalKeyboardKey.escape): DismissIntent(),
          },
          actions: {
            DismissIntent: CallbackAction<DismissIntent>(
              onInvoke: (_) {
                _closePopup(back: true);
                return null;
              },
            ),
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) {
                _openPopup(index);
                return null;
              },
            ),
          },
          child: GestureDetector(
            key: Key('error marker ${error.line}'),
            onTap: () => _openPopup(index, focusMarker: true),
            child: ListenableBuilder(
              listenable: _markers[index],
              builder: (context, _) => Container(
                width: 24,
                height: 24,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: _open == index ? ws.hoverCard : null,
                  boxShadow: _markers[index].hasFocus ? focusRing(ws) : null,
                ),
                child: Icon(
                  LucideIcons.triangleAlert,
                  size: WsMetrics.iconMd,
                  color: ws.danger,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (_stored == null) return const LoadingRow();
    final ws = context.ws;
    final mono = codeStyle(context);
    final errors = _errors;
    final line = _lineHeight(context);
    final described = errors.isEmpty
        ? null
        : errors
              .map((error) => 'Line ${error.line}: ${error.message}')
              .join('. ');
    final field = ListenableBuilder(
      listenable: Listenable.merge([_text, ?widget.values]),
      builder: (context, _) => LayoutBuilder(
        builder: (context, constraints) {
          _text.changed = switch (_review?.line) {
            final line? => lineRange(_text.text, line),
            null => null,
          };
          final width = measureText(
            _text.text,
            mono,
            MediaQuery.textScalerOf(context),
          ).width;
          return SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: SizedBox(
              width: math.max(constraints.maxWidth, width + WsMetrics.space2),
              child: Semantics(
                validationResult: errors.isEmpty
                    ? SemanticsValidationResult.none
                    : SemanticsValidationResult.invalid,
                hint: described,
                child: TextField(
                  key: const Key('capability code'),
                  controller: _text,
                  focusNode: _focus,
                  maxLines: null,
                  keyboardType: TextInputType.multiline,
                  inputFormatters: [if (widget.mcpServer) _chips],
                  style: mono,
                  decoration: InputDecoration.collapsed(
                    hintText: 'Code',
                    hintStyle: mono.copyWith(color: ws.textFaint),
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
    final review = _review;
    final changed = review?.line;
    return Stack(
      clipBehavior: Clip.none,
      children: [
        Padding(
          padding: const EdgeInsetsDirectional.only(start: _lane),
          child: field,
        ),
        if (review != null && changed != null)
          PositionedDirectional(
            start: _lane,
            end: 0,
            top: 0,
            bottom: 0,
            child: LightSeam(
              key: const Key('code seam'),
              lights: review.state.seamLights,
              change: review.change,
              radius: 1,
              room: const .symmetric(
                horizontal: WsMetrics.space2,
                vertical: WsMetrics.space1,
              ),
              child: const SizedBox.expand(),
            ),
          ),
        if (review != null && changed != null)
          PositionedDirectional(
            start: _lane,
            top: changed * line + WsMetrics.space1,
            child: CodeReviewBar(
              key: const Key('code review'),
              review: review,
              keepFocus: _keep,
              keep: _keepChange,
              revert: _revertChange,
            ),
          ),
        for (final (index, error) in errors.indexed)
          PositionedDirectional(
            start: 0,
            top: (error.line - 1) * line + (line - 24) / 2,
            child: _marker(context, index, error),
          ),
      ],
    );
  }
}

class _Read {
  _Read(this.code, this.typed, this.stored);

  final String code;
  final String? typed;
  final String stored;
}

class _ErrorPopup extends StatelessWidget {
  const _ErrorPopup({required this.error, required this.fixFocus, this.onFix});

  final BridgeDiagnostic error;
  final FocusNode fixFocus;
  final VoidCallback? onFix;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      scopesRoute: true,
      namesRoute: true,
      explicitChildNodes: true,
      label: 'Syntax error, line ${error.line}',
      child: FloatingPanel(
        key: const Key('error popup'),
        padding: const EdgeInsetsDirectional.fromSTEB(
          WsMetrics.space3,
          WsMetrics.space2,
          WsMetrics.space3,
          WsMetrics.space2,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space2,
          children: [
            Icon(
              LucideIcons.triangleAlert,
              size: WsMetrics.iconSm,
              color: ws.danger,
            ),
            Text(
              error.message,
              style: TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
            ),
            if (onFix case final fix?) ...[
              SizedBox(
                height: WsMetrics.space5,
                child: VerticalDivider(width: 1, color: ws.border),
              ),
              GhostButton(
                key: const Key('fix with tide'),
                icon: LucideIcons.sparkles,
                label: 'Fix with Tide',
                focusNode: fixFocus,
                onPressed: fix,
              ),
            ],
          ],
        ),
      ),
    );
  }
}
