import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart' show NumberFormat;

import '../after_build.dart';
import '../controls.dart';
import '../editing/first_letters.dart';
import 'stored_name.dart';
import '../text.dart';
import '../rust/api/calculation.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'formula_field.dart';
import 'formula_references.dart';
import 'formula_text.dart';
import 'page_block.dart';
import 'page_views.dart';
import 'pending_values.dart';
import 'table_cells.dart';
import 'table_view_parts.dart' show MoreMenu, touchFirst;
import 'workspace_state.dart';
import '../owns.dart';

String calculationText(BridgeLine line, NumberFormat numbers) =>
    line.kind == .number
    ? fieldNumberText(null, numbers, double.parse(line.value), computed: true)
    : line.value;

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
              block: _block,
              views: widget.views,
              focusLabel: _labelled == line.id,
              known: () => _known(line),
              linked: (token) => _linkTargets[token],
              onEdit: () {
                if (_references.isEmpty) unawaited(_loadReferences());
              },
              onLabelled: () => _labelled = null,
              remove: () => unawaited(_remove(line)),
            ),
          _AddLine(onAdd: () => unawaited(_add())),
        ],
      ],
    );
  }
}

class const _Line({
  super.key,
  required final BridgeLine line,
  required final String block,
  required final PageViews views,
  required final bool focusLabel,
  required final List<Suggestion> Function() known,
  required final List<Suggestion>? Function(String token) linked,
  required final VoidCallback onEdit,
  required final VoidCallback onLabelled,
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
  late final _labelFocus = own(FocusNode(debugLabel: 'Line label'));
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
    if (_typing) return beforeFrame(_input, event);
    final typed = event.character;
    if (typed == null || !printableKey(typed)) {
      return .ignored;
    }
    _type(typed);
    return .handled;
  }

  BridgeLine get _line => widget.line;

  DraftTarget _part(String field) => widget.views.state.pendingValues.editing(
    draftAt(widget.block, row: _line.id, field: field, view: widget.views.page),
    _line,
  );

  int get _version => widget.views.state.pendingValues.version(_line);

  Future<void> _set({
    String? label,
    String? formula,
    LineStyle? style,
    int? version,
  }) => widget.views.write(
    mutation(
      .setLine,
      page: widget.views.page,
      block: widget.block,
      line: _line.id,
      field: label != null
          ? 'label'
          : formula != null
          ? 'formula'
          : 'style',
      version: version ?? _version,
      lineSetup: LineSetup(
        label: label ?? _line.label,
        formula: formula ?? _line.formula,
        style: style ?? _line.style,
      ),
    ),
    [widget.block],
  );

  @override
  void initState() {
    super.initState();
    _letters = FirstLetters(focus: _valueFocus, onText: _type);
    _takeLabel();
  }

  @override
  void didUpdateWidget(_Line old) {
    super.didUpdateWidget(old);
    _takeLabel();
  }

  @override
  void dispose() {
    _letters.dispose();
    super.dispose();
  }

  void _takeLabel() {
    if (!widget.focusLabel) return;
    widget.onLabelled();
    afterBuild(_labelFocus.requestFocus);
  }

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
    final label = NameField(
      owner: widget.views.state,
      target: _part('label'),
      stored: _line.label,
      live: false,
      rename: (version, label) => _set(label: label, version: version),
      focusNode: _labelFocus,
      style: text,
      onSubmitted: () => heading ? null : _edit(),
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
                    finishing: widget.views.state.finishing,
                    target: _part('formula'),
                    input: _typing ? _takeInput : null,
                    submit: _start == .submit,
                    formula: _line.formula,
                    names: _line.references,
                    known: widget.known,
                    linked: widget.linked,
                    onCommit: (formula, version) =>
                        _set(formula: formula, version: version),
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
    final value = calculationText(
      _line,
      NumberFormat.decimalPattern(numbersLocale(context)),
    );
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
