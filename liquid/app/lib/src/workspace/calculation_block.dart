import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart' show NumberFormat;

import '../after_build.dart';
import '../controls.dart';
import '../editing/first_letters.dart';
import '../pasted_keys/name_text.dart';
import '../text.dart';
import '../rust/api/calculation.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../finishing.dart';
import 'follow.dart';
import 'formula_field.dart';
import 'formula_references.dart';
import 'formula_text.dart';
import 'page_block.dart';
import 'pending_setup.dart';
import 'pending_values.dart';
import 'table_cells.dart';
import 'table_view_parts.dart' show MoreMenu, touchFirst;
import 'workspace_state.dart';
import '../owns.dart';

const lineHeight = 30.0;
const valueWidth = 120.0;

class const CalculationBlock({
  super.key,
  required super.views,
  required super.view,
}) extends PageBlock {
  @override
  State<CalculationBlock> createState() => _CalculationBlockState();
}

class _CalculationBlockState() extends State<CalculationBlock> {
  List<BridgeLine>? _lines;
  int _reads = 0;
  late final BlockWatch _changes;
  String? _labelled;
  Object? _adding;
  List<Suggestion> _references = const [];
  Map<String, List<Suggestion>> _linkTargets = const {};
  late final FollowedSources _sourcesFollowed = FollowedSources(
    _state,
    changed: () => unawaited(_read()),
    failed: _report,
  );

  WorkspaceState get _state => widget.views.state;
  String get _page => widget.views.page;
  String get _block => widget.view.block;

  @override
  void initState() {
    super.initState();
    _state.pendingPlacementsDropped.addListener(_forgetAdd);
    _changes = BlockWatch(widget.views, widget.view.block, _read, _report);
  }

  @override
  void dispose() {
    _state.pendingPlacementsDropped.removeListener(_forgetAdd);
    _changes.dispose();
    _sourcesFollowed.dispose();
    super.dispose();
  }

  void _report(Object error) {
    if (mounted) _state.readFailed(error);
  }

  Future<void> _read() async {
    final read = ++_reads;
    final BridgeAnswer answer;
    try {
      answer = await _state.read(
        query(.calculation, page: _page, block: _block),
      );
    } on Object catch (error) {
      _report(error);
      return;
    }
    if (!mounted || read != _reads) return;
    _sourcesFollowed.sync(answer.follows);
    setState(() => _lines = answer.lines);
  }

  Future<BridgeApplied> _write(BridgeMutation change) =>
      widget.views.write(change, [_block]);

  PendingSetup<LineSetup> _pending(BridgeLine line) {
    final (state, page, block, id) = (_state, _page, _block, line.id);
    return PendingSetup(
      state,
      'line/$block/$id',
      _setupOf(line),
      line,
      () async {
        final stored = await state.read(
          query(.calculation, page: page, block: block),
        );
        return _setupOf(stored.lines.firstWhere((kept) => kept.id == id));
      },
    );
  }

  Future<void> Function() _set(
    String line,
    LineSetup before,
    LineSetup setup,
  ) => widget.views.writing(
    mutation(
      .setLine,
      page: _page,
      block: _block,
      line: line,
      lineSetup: setup,
      named: [before.label, before.formula, before.style.name],
    ),
    [_block],
  );

  void _forgetAdd() => _adding = null;

  Future<void> _add() async {
    final lines = _lines;
    if (lines == null) return;
    final adding = _adding = Object();
    try {
      final added = await _write(
        mutation(
          .addLine,
          page: _page,
          block: _block,
          after: lines.isEmpty ? null : lines.last.id,
          lineSetup: const LineSetup(label: '', formula: '', style: .plain),
        ),
      );
      if (mounted && _adding == adding) setState(() => _labelled = added.line);
    } on Object catch (_) {}
  }

  Future<void> _remove(BridgeLine line) =>
      _write(mutation(.removeLine, page: _page, block: _block, line: line.id))
          .then((_) {}, onError: (Object _) {});

  Future<void> _loadReferences() async {
    try {
      final loaded = await loadFormulaReferences(
        _state,
        page: _page,
        except: _block,
      );
      if (mounted) {
        setState(() {
          _references = loaded.names;
          _linkTargets = loaded.links;
        });
      }
    } on Object catch (error) {
      _report(error);
    }
  }

  List<Suggestion> _known(BridgeLine editing) => [
    for (final line in _lines ?? const <BridgeLine>[])
      if (line.id != editing.id &&
          line.label.isNotEmpty &&
          line.style != .heading)
        suggestReference(
          line.label,
          'Line',
          '{$_page.$_block.${line.id}}',
          local: true,
        ),
    ..._references,
    Suggestion('ABOVE', 'The lines above, up to a heading'),
    ...formulaFunctions,
  ];

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final lines = _lines;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        SizedBox(
          height: 32,
          child: Row(
            children: [
              Icon(LucideIcons.calculator, size: 16, color: ws.textFaint),
              const SizedBox(width: WsMetrics.space3),
              Expanded(
                child: ViewTitle(views: widget.views, view: widget.view),
              ),
            ],
          ),
        ),
        if (lines != null) ...[
          for (final line in lines)
            _Line(
              key: ValueKey(line.id),
              line: line,
              finishing: _state.finishing,
              drafts: _state.pendingValues.drafts,
              pending: _pending(line),
              focusLabel: _labelled == line.id,
              known: () => _known(line),
              linked: (token) => _linkTargets[token],
              onEdit: () {
                if (_references.isEmpty) unawaited(_loadReferences());
              },
              onLabelled: () => _labelled = null,
              set: (before, setup) => _set(line.id, before, setup),
              onSettled: () {
                if (mounted) setState(() {});
              },
              remove: () => unawaited(_remove(line)),
            ),
          _AddLine(onAdd: () => unawaited(_add())),
        ],
      ],
    );
  }
}

LineSetup _setupOf(BridgeLine line) =>
    LineSetup(label: line.label, formula: line.formula, style: line.style);

class const _Line({
  super.key,
  required final BridgeLine line,
  required final Finishing finishing,
  required final Set<UnsentText> drafts,
  required final PendingSetup<LineSetup> pending,
  required final bool focusLabel,
  required final List<Suggestion> Function() known,
  required final List<Suggestion>? Function(String token) linked,
  required final VoidCallback onEdit,
  required final VoidCallback onLabelled,
  required final Future<void> Function() Function(
    LineSetup before,
    LineSetup setup,
  )
  set,
  required final VoidCallback onSettled,
  required final VoidCallback remove,
}) extends StatefulWidget {
  @override
  State<_Line> createState() => _LineState();
}

enum _Start() {
  open,
  typing,
  submit,
}

class _LineState() extends State<_Line> with Owns {
  late final _label = own(TextEditingController(text: widget.line.label));
  late final _labelFocus = own(FocusNode(debugLabel: 'Line label'));
  late final VoidCallback _finished;
  bool _hovered = false;
  late final _input = own(FormulaText());
  _Start? _start;
  late final _valueFocus = own(FocusNode(onKeyEvent: _valueKey));
  late final FirstLetters _letters;

  bool get _typing => _start == .typing || _start == .submit;

  void _edit([_Start start = .open]) {
    widget.onEdit();
    setState(() => _start = start);
  }

  void _type(String text) {
    _input.value = textAtEnd(_typing ? _input.text + text : text);
    if (!_typing) _edit(.typing);
  }

  FormulaText _takeInput() {
    final pending = _letters.currentTextEditingValue;
    if (!pending.composing.isCollapsed) {
      _input.value = pending.replaced(
        const TextRange.collapsed(0),
        _input.text,
      );
    }
    return _input;
  }

  KeyEventResult _valueKey(FocusNode _, KeyEvent event) {
    if (_letters.takes(event)) return .skipRemainingHandlers;
    final keys = HardwareKeyboard.instance;
    if (event is KeyUpEvent || keys.isMetaPressed || keys.isControlPressed) {
      return .ignored;
    }
    final key = event.logicalKey;
    if (!_typing && key == .space) return .ignored;
    if (_typing && (key == .enter || key == .numpadEnter)) {
      _start = .submit;
      return .handled;
    }
    final typed = event.character;
    if (typed == null ||
        typed.isEmpty ||
        typed.codeUnitAt(0) < 32 ||
        typed == '\x7f') {
      return .ignored;
    }
    _type(typed);
    return .handled;
  }

  BridgeLine get _line => widget.line;

  LineSetup get _setup => widget.pending.value;

  Future<void> _set({String? label, String? formula, LineStyle? style}) {
    final before = _setup;
    return widget.pending
        .edit(
          (now) => LineSetup(
            label: label ?? now.label,
            formula: formula ?? now.formula,
            style: style ?? now.style,
          ),
          (next) => widget.set(before, next),
        )
        .whenComplete(widget.onSettled);
  }

  @override
  void initState() {
    super.initState();
    _letters = FirstLetters(focus: _valueFocus, onText: _type);
    _labelFocus.addListener(_leftLabel);
    _finished = widget.finishing.add(_saveLabel);
    _takeLabel();
  }

  @override
  void didUpdateWidget(_Line old) {
    super.didUpdateWidget(old);
    final label = _setup.label;
    if (!_labelFocus.hasFocus && _label.text != label) {
      writeText(_label, TextEditingValue(text: label));
    }
    _takeLabel();
  }

  @override
  void dispose() {
    _letters.dispose();
    _finished();
    _saveLabel();
    super.dispose();
  }

  void _takeLabel() {
    if (!widget.focusLabel) return;
    widget.onLabelled();
    afterBuild(_labelFocus.requestFocus);
  }

  void _leftLabel() {
    if (_labelFocus.hasFocus) return;
    _saveLabel();
  }

  void _saveLabel() => _set(label: _label.text).ignore();

  void _restyle(LineStyle style) => _set(style: style).ignore();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = _line.style;
    final heading = style == .heading;
    final total = style == .total;
    final subtotal = style == .subtotal;
    final text = TextStyle(
      fontSize: heading
          ? WsMetrics.fsSmall
          : total
          ? 15.0
          : WsMetrics.fsUi,
      fontWeight: total
          ? WsMetrics.fwBold
          : subtotal
          ? WsMetrics.fwSemibold
          : WsMetrics.fwRegular,
      color: heading ? ws.textFaint : ws.text,
    );
    final menu = MoreMenu(
      key: const Key('line actions'),
      visible: _hovered || touchFirst,
      plain: [
        (LucideIcons.text, 'Plain line', () => _restyle(.plain)),
        (LucideIcons.heading3, 'Heading', () => _restyle(.heading)),
        (LucideIcons.sigma, 'Subtotal', () => _restyle(.subtotal)),
        (LucideIcons.equal, 'Total', () => _restyle(.total)),
      ],
      items: [(LucideIcons.trash, 'Delete line', widget.remove)],
    );
    final label = NameText(
      controller: _label,
      focusNode: _labelFocus,
      style: text,
      onSubmitted: (_) => heading ? null : _edit(),
      decoration: .collapsed(hintText: heading ? 'Heading' : 'Label'),
    );
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Container(
        height: heading ? 28 : lineHeight,
        padding: .only(
          left: WsMetrics.space3,
          top: heading ? WsMetrics.space3 : 0,
        ),
        decoration: BoxDecoration(
          color: subtotal ? ws.subtle : null,
          border: heading
              ? null
              : total
              ? Border(top: BorderSide(color: ws.text, width: 2))
              : Border(bottom: BorderSide(color: ws.border)),
        ),
        child: Row(
          children: [
            Expanded(child: label),
            if (!heading) ...[
              if (_start != null)
                Expanded(
                  child: FormulaField(
                    finishing: widget.finishing,
                    line: (id: _line.id, drafts: widget.drafts),
                    input: _typing ? _takeInput : null,
                    submit: _start == .submit,
                    formula: _line.formula,
                    names: _line.references,
                    known: widget.known,
                    linked: widget.linked,
                    onCommit: (formula) => _set(formula: formula),
                    onDone: () => setState(() => _start = null),
                  ),
                )
              else ...[
                if (_hovered && isComputed(_line.formula))
                  Expanded(
                    child: Text(
                      '= ${namedFormula(_line.formula, _line.references)}',
                      overflow: .ellipsis,
                      style: TextStyle(
                        fontFamily: WsMetrics.fontMono.first,
                        fontSize: WsMetrics.fsCaption,
                        color: ws.textFaint,
                      ),
                    ),
                  ),
                const SizedBox(width: 10),
                _value(ws, text),
              ],
            ],
            menu,
          ],
        ),
      ),
    );
  }

  Widget _value(WsPalette ws, TextStyle text) {
    final empty = _line.value.isEmpty;
    final style = text.copyWith(
      color: _line.kind == .error
          ? ws.danger
          : empty
          ? ws.textFaint
          : null,
      fontFeatures: const [.tabularFigures()],
    );
    final value = _line.kind == .number
        ? numberText(
            NumberFormat.decimalPattern(numbersLocale(context)),
            double.parse(_line.value),
          )
        : _line.value;
    Widget child = Text(
      empty && _hovered ? 'Value' : value,
      textAlign: .right,
      overflow: .ellipsis,
      style: style,
    );
    if (_line.kind == .error && _line.value == '#NAME?') {
      if (resolveNames(_line.formula, widget.known()).$2 case final message?) {
        child = FormulaIssue(message, child);
      }
    }
    return TapButton(
      key: ValueKey('value ${_line.id}'),
      label: empty ? 'Value' : null,
      focusNode: _valueFocus,
      onTap: _edit,
      child: SizedBox(width: valueWidth, child: child),
    );
  }
}

class const _AddLine({required final VoidCallback onAdd})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return TapButton(
      onTap: onAdd,
      child: SizedBox(
        height: lineHeight,
        child: Row(
          children: [
            const SizedBox(width: WsMetrics.space3),
            Icon(LucideIcons.plus, size: 14, color: ws.textFaint),
            const SizedBox(width: WsMetrics.space2),
            Text('Add a line', style: compactStyle(ws.textFaint)),
          ],
        ),
      ),
    );
  }
}
