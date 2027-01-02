import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../agent/prompt_formatter.dart';
import '../controls.dart';
import '../editing/line_field.dart';
import '../editing/line_look.dart';
import '../editing/lines.dart';
import '../highlight.dart';
import '../line_colours.dart';
import '../menu.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/replica.dart';
import '../session/agents_state.dart' show HostAgent;
import '../theme/icons.dart';
import '../theme/light_seam.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/code_block.dart';
import '../workspace/formula_text.dart' show chipMark;
import '../workspace/pending_values.dart';
import '../workspace/workspace_state.dart';
import 'check.dart';
import 'sync_report.dart';
import 'tide_fix.dart';
import 'value_chips.dart';
import 'value_slots.dart';
import '../owns.dart';

abstract interface class CodeDocuments() {
  Future<String> codeText(String code);

  Future<void> setCodeText(String code, String text, {String? basedOn});
}

class const WorkspaceCodeDocuments(final LiquidWorkspace workspace)
    implements CodeDocuments {
  @override
  Future<String> codeText(String code) =>
      workspace.capabilitiesCodeText(code: code);

  @override
  Future<void> setCodeText(String code, String text, {String? basedOn}) =>
      workspace.capabilitiesSetCodeText(
        code: code,
        text: text,
        basedOn: basedOn,
      );
}

const checkPause = Duration(milliseconds: 500);

const double _lane = 34;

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

class const CodeEditor({
  super.key,
  required final CodeDocuments documents,
  required final CodeChecks checks,
  required final String code,
  required final String fileName,
  final List<HostAgent> agents = const [],
  final bool mcpServer = false,
  final ValueListenable<List<HostValueKeys>>? values,
  final void Function(String text)? statusNotice,
  final WorkspaceState? workspace,
  final AskTide? askTide,
  final Object? revision,
}) extends StatefulWidget {
  @override
  State<CodeEditor> createState() => _CodeEditorState();
}

class _CodeEditorState() extends State<CodeEditor> with Owns {
  late final _text = own(TextEditingController());
  late final _colours = LineColours(languageOf(widget.fileName));
  final _field = GlobalKey<LineFieldState>();
  List<TextRange> _errorRanges = const [];
  late final _focus = own(
    FocusNode(
      debugLabel: 'Capability code',
      onKeyEvent: (_, event) => _key(event),
    ),
  );
  late final _chips = ValueChipFormatter(
    onKept: (count) => widget.statusNotice?.call(keptNotice(count)),
  );
  late final _keys = PromptFormatter(
    onKeys: (_) => widget.statusNotice?.call(keyLeftOut),
    fillSecret: (_) => false,
  );
  final _chipKeys = <GlobalKey<ValueChipState>>[];
  final _popups = <OverlayPortalController>[];
  final _markers = <FocusNode>[];
  late final _fix = own(FocusNode(debugLabel: 'Fix with Tide'));
  late final _keep = own(FocusNode(debugLabel: 'Keep Tide’s change'));
  late final _review = switch (widget.workspace) {
    final state? => own(CodeReview(state, widget.code, widget.agents)),
    null => null,
  };
  String? _arrived;
  late final _read = own(ValueNotifier<_Read?>(null));

  late final _drafts = widget.workspace?.pendingValues.drafts;
  late UnsentText? _draft = _drafts
      ?.where((draft) => draft.place == draftAt(widget.code))
      .firstOrNull;
  String? _stored;
  String? _base;
  String _last = '';
  Timer? _pause;
  int? _open;
  Future<void> _writing = Future.value();

  @override
  void initState() {
    super.initState();
    listen(_text, _typed);
    listen(_focus, _left);
    listen(widget.checks, _checked);
    listen(widget.checks.opened, _openRequested);
    listen(_review, _reviewed);
    listen(_read, _showRead);
    unawaited(_reload());
  }

  @override
  void didUpdateWidget(CodeEditor old) {
    super.didUpdateWidget(old);
    _review?.agents = widget.agents;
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
    final unsaved = read.typed != _stored || _base != _stored;
    if (unsaved) return;
    _base = _draft?.from as String? ?? read.stored;
    final text = _draft?.text ?? read.stored;
    if (text != _stored) {
      final shown = widget.mcpServer ? displayOf(text) : text;
      final at = _stored == null ? 0 : _text.selection.baseOffset;
      _stored = text;
      _last = shown;
      _text.value = TextEditingValue(
        text: shown,
        selection: .collapsed(offset: at.clamp(0, shown.length)),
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
    final editor = widget;
    _writing = _writing.then((_) async {
      try {
        await editor.documents.setCodeText(editor.code, next, basedOn: _base);
        _base = next;
        _drafts?.remove(_draft);
        _draft = null;
      } on Object catch (error) {
        final why = 'Could not save ${editor.fileName}. $error';
        _drafts?.remove(_draft);
        _draft = UnsentText(draftAt(editor.code), next, from: _base)
          ..refusal = why;
        _drafts?.add(_draft!);
        editor.statusNotice?.call(why);
      }
    });
    unawaited(editor.workspace?.track(_writing));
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
      _markers.add(own(FocusNode(debugLabel: 'Error marker')));
      _popups.add(OverlayPortalController());
    }
    if (_open != null && _open! >= errors.length) _closePopup();
    setState(() {
      final length = _text.text.length;
      _errorRanges = [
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

  void _edit(TextEditingValue value) {
    _text.value = value;
    _field.currentState?.revealCaret();
  }

  LineLook _look(int line, Lines lines) {
    final start = lines.startOf(line);
    final text = lines.shown(line);
    var pieces = _colours.pieces(context, lines, line);
    if (_review?.line case final changed? when changed == line + 1) {
      final range = lineRange(text, 1);
      final ws = context.ws;
      pieces = replaced(
        pieces,
        range,
        (piece) => LinePiece(
          piece.length,
          (piece.style ?? const TextStyle()).copyWith(
            backgroundColor: ws.tideUnder,
            decoration: .underline,
            decorationColor: ws.tide,
            decorationThickness: 2,
          ),
        ),
      );
    }
    if (widget.mcpServer) {
      for (
        var at = text.indexOf(chipMark);
        at >= 0;
        at = text.indexOf(chipMark, at + 1)
      ) {
        if (_chip(start + at) case final chip?) {
          pieces = replaced(
            pieces,
            TextRange(start: at, end: at + 1),
            (_) => .chip(1, chip),
          );
        }
      }
    }
    return LineLook(pieces: pieces);
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is KeyUpEvent || _stored == null) return .ignored;
    final value = _text.value;
    if (!value.composing.isCollapsed) return .ignored;
    final keys = HardwareKeyboard.instance;
    final key = event.logicalKey;
    if (key == .f8) {
      _step(keys.isShiftPressed ? -1 : 1);
      return .handled;
    }
    if (keys.isMetaPressed || keys.isControlPressed || keys.isAltPressed) {
      return .ignored;
    }
    final selection = value.selection;
    if (!selection.isValid) return .ignored;
    if (key == .tab) {
      _edit(indentLines(value, out: keys.isShiftPressed));
      return .handled;
    }
    if (keys.isShiftPressed) return .ignored;
    final text = value.text;
    final at = selection.baseOffset;
    switch (key) {
      case .escape:
        if (_open != null) {
          _closePopup();
        } else {
          _focus.unfocus();
        }
      case .enter || .numpadEnter:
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
      case .backspace when widget.mcpServer:
        if (selection.isCollapsed) {
          final chip = chipBefore(text, at);
          if (chip == null) return .ignored;
          _text.selection = TextSelection(
            baseOffset: chip.keyStart,
            extentOffset: chip.end,
          );
        } else {
          final removed = removeEntry(value);
          if (removed == null) return .ignored;
          _edit(removed);
        }
      default:
        return .ignored;
    }
    return .handled;
  }

  void _step(int by) {
    final ranges = _errorRanges;
    if (ranges.isEmpty) return;
    final caret = _text.selection.baseOffset;
    final count = ranges.length;
    var index = by > 0
        ? ranges.indexWhere((range) => range.start > caret)
        : ranges.lastIndexWhere((range) => range.start < caret);
    if (index < 0) index = by > 0 ? 0 : count - 1;
    _text.selection = .collapsed(offset: ranges[index].start);
    _openPopup(index);
  }

  double _lineHeight(BuildContext context) =>
      MediaQuery.textScalerOf(context).scale(context.look.used(.code).size) *
      (WsMetrics.lhCode / WsMetrics.fsCode);

  Widget _marker(BuildContext context, int index, BridgeDiagnostic error) {
    final ws = context.ws;
    final label = 'Syntax error, line ${error.line}: ${error.message}';
    return AnchoredMenu(
      controller: _popups[index],
      onClose: () => _closePopup(back: true),
      onLeave: _closePopup,
      menu: (context) => _ErrorPopup(
        error: error,
        fixFocus: _fix,
        onFix: widget.askTide == null
            ? null
            : () => unawaited(_fixWithTide(error)),
      ),
      child: Semantics(
        button: true,
        label: label,
        child: FocusableActionDetector(
          focusNode: _markers[index],
          mouseCursor: SystemMouseCursors.click,
          shortcuts: const {SingleActivator(.escape): DismissIntent()},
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
                alignment: .center,
                decoration: BoxDecoration(
                  shape: .circle,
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
    final review = _review;
    final changed = review?.line;
    final field = ListenableBuilder(
      listenable: .merge([widget.values]),
      builder: (context, _) => LineField(
        key: _field,
        controller: _text,
        focusNode: _focus,
        style: mono,
        wrap: false,
        height: .whole,
        inputFormatters: [widget.mcpServer ? _chips : _keys],
        onLines: _colours.follow,
        look: _look,
        gutter: (context, index) => SizedBox(
          width: _lane,
          height: line,
          child: Stack(
            clipBehavior: .none,
            children: [
              for (final (at, error) in errors.indexed)
                if (error.line == index + 1)
                  PositionedDirectional(
                    start: 0,
                    top: (line - 24) / 2,
                    child: _marker(context, at, error),
                  ),
            ],
          ),
        ),
        row: (context, index) => review != null && changed == index + 1
            ? Padding(
                padding: const EdgeInsetsDirectional.only(
                  start: _lane,
                  top: WsMetrics.space1,
                ),
                child: Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: CodeReviewBar(
                    key: const Key('code review'),
                    review: review,
                    keepFocus: _keep,
                    keep: _keepChange,
                    revert: _revertChange,
                  ),
                ),
              )
            : null,
        marks: [
          for (final range in _errorRanges)
            LineMark(range, ws.danger, wave: true),
        ],
        hint: 'Code',
        semanticHint: described,
        validation: errors.isEmpty ? .none : .invalid,
      ),
    );
    return Stack(
      clipBehavior: .none,
      children: [
        KeyedSubtree(
          key: const Key('capability code'),
          child: widget.mcpServer
              ? field
              : KeyPastes(keys: _keys, child: field),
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
      ],
    );
  }
}

class _Read(final String code, final String? typed, final String stored);

class const _ErrorPopup({
  required final BridgeDiagnostic error,
  required final FocusNode fixFocus,
  final VoidCallback? onFix,
}) extends StatelessWidget {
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
        padding: const .fromSTEB(
          WsMetrics.space3,
          WsMetrics.space2,
          WsMetrics.space3,
          WsMetrics.space2,
        ),
        child: Row(
          mainAxisSize: .min,
          spacing: WsMetrics.space2,
          children: [
            SmallIcon(LucideIcons.triangleAlert, ws.danger),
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
