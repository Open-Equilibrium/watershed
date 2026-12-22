import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../text.dart';
import '../rust/api/calculation.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'block_title_field.dart';
import 'follow.dart';
import 'formula_field.dart';
import 'formula_references.dart';
import 'formula_text.dart';
import 'page_block.dart';
import 'pending_setup.dart';
import 'table_view_parts.dart' show MoreMenu, touchFirst;
import 'workspace_state.dart';

const lineHeight = 30.0;
const valueWidth = 120.0;

class CalculationBlock extends PageBlock {
  const CalculationBlock({
    super.key,
    required super.views,
    required super.view,
  });

  @override
  State<CalculationBlock> createState() => _CalculationBlockState();
}

class _CalculationBlockState extends NamedBlockState<CalculationBlock> {
  _CalculationBlockState() : super('Calculation title');

  List<BridgeLine>? _lines;
  int _reads = 0;
  late final BlockWatch _changes;
  String? _editing;
  String? _labelled;
  Object? _adding;
  List<Suggestion> _references = const [];
  Map<String, List<Suggestion>> _linkTargets = const {};
  late final FollowedSources _sourcesFollowed = FollowedSources(
    _state.workspace,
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
        query(BridgeQueryKind.calculation, page: _page, block: _block),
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

  PendingSetup<BridgeLineSetup> _pending(BridgeLine line) {
    final (state, page, block, id) = (_state, _page, _block, line.id);
    return PendingSetup(
      state,
      'line/$block/$id',
      _setupOf(line),
      line,
      () async {
        final stored = await state.read(
          query(BridgeQueryKind.calculation, page: page, block: block),
        );
        return _setupOf(stored.lines.firstWhere((kept) => kept.id == id));
      },
    );
  }

  Future<void> _set(String line, BridgeLineSetup setup) => widget.views.write(
    mutation(
      BridgeMutationKind.setLine,
      page: _page,
      block: _block,
      line: line,
      lineSetup: setup,
    ),
    [_block],
    shouldReport: unreported,
  );

  void _forgetAdd() => _adding = null;

  Future<void> _add() async {
    final lines = _lines;
    if (lines == null) return;
    final adding = _adding = Object();
    try {
      final added = await _write(
        mutation(
          BridgeMutationKind.addLine,
          page: _page,
          block: _block,
          after: lines.isEmpty ? null : lines.last.id,
          lineSetup: const BridgeLineSetup(
            label: '',
            formula: '',
            style: BridgeLineStyle.plain,
          ),
        ),
      );
      if (mounted && _adding == adding) setState(() => _labelled = added.line);
    } on Object catch (_) {}
  }

  Future<void> _remove(BridgeLine line) => _write(
    mutation(
      BridgeMutationKind.removeLine,
      page: _page,
      block: _block,
      line: line.id,
    ),
  ).then((_) {}, onError: (Object _) {});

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
    } on Object catch (_) {}
  }

  List<Suggestion> _known(BridgeLine editing) => [
    for (final line in _lines ?? const <BridgeLine>[])
      if (line.id != editing.id &&
          line.label.isNotEmpty &&
          line.style != BridgeLineStyle.heading)
        Suggestion(
          line.label,
          'Line',
          reference: Reference('{$_page.$_block.${line.id}}', line.label),
        ),
    ..._references,
    const Suggestion('ABOVE', 'The lines above, up to a heading'),
    for (final name in formulaFunctions) Suggestion(name, 'Function'),
  ];

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final lines = _lines;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SizedBox(
          height: 32,
          child: Row(
            children: [
              Icon(LucideIcons.calculator, size: 16, color: ws.textFaint),
              const SizedBox(width: WsMetrics.space3),
              Expanded(
                child: BlockTitleField(
                  controller: name.controller,
                  focusNode: nameFocus,
                ),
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
              pending: _pending(line),
              editing: _editing == line.id,
              focusLabel: _labelled == line.id,
              known: () => _known(line),
              linked: (token) => _linkTargets[token],
              onEdit: () {
                if (_references.isEmpty) unawaited(_loadReferences());
                setState(() => _editing = line.id);
              },
              onDone: () => setState(() {
                if (_editing == line.id) _editing = null;
              }),
              onLabelled: () => _labelled = null,
              set: (setup) => _set(line.id, setup),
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

BridgeLineSetup _setupOf(BridgeLine line) => BridgeLineSetup(
  label: line.label,
  formula: line.formula,
  style: line.style,
);

class _Line extends StatefulWidget {
  const _Line({
    super.key,
    required this.line,
    required this.finishing,
    required this.pending,
    required this.editing,
    required this.focusLabel,
    required this.known,
    required this.linked,
    required this.onEdit,
    required this.onDone,
    required this.onLabelled,
    required this.set,
    required this.onSettled,
    required this.remove,
  });

  final BridgeLine line;
  final Set<VoidCallback> finishing;
  final PendingSetup<BridgeLineSetup> pending;
  final bool editing;
  final bool focusLabel;
  final List<Suggestion> Function() known;
  final List<Suggestion>? Function(String token) linked;
  final VoidCallback onEdit;
  final VoidCallback onDone;
  final VoidCallback onLabelled;
  final Future<void> Function(BridgeLineSetup setup) set;
  final VoidCallback onSettled;
  final VoidCallback remove;

  @override
  State<_Line> createState() => _LineState();
}

class _LineState extends State<_Line> {
  late final _label = TextEditingController(text: widget.line.label);
  final _labelFocus = FocusNode(debugLabel: 'Line label');
  bool _hovered = false;

  BridgeLine get _line => widget.line;

  BridgeLineSetup get _setup => widget.pending.value;

  Future<void> _set({String? label, String? formula, BridgeLineStyle? style}) =>
      widget.pending
          .edit(
            (now) => BridgeLineSetup(
              label: label ?? now.label,
              formula: formula ?? now.formula,
              style: style ?? now.style,
            ),
            widget.set,
          )
          .whenComplete(widget.onSettled);

  @override
  void initState() {
    super.initState();
    _labelFocus.addListener(_leftLabel);
    widget.finishing.add(_saveLabel);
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
    widget.finishing.remove(_saveLabel);
    _saveLabel();
    _label.dispose();
    _labelFocus.dispose();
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

  void _restyle(BridgeLineStyle style) => _set(style: style).ignore();

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = _line.style;
    final heading = style == BridgeLineStyle.heading;
    final total = style == BridgeLineStyle.total;
    final subtotal = style == BridgeLineStyle.subtotal;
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
        (LucideIcons.text, 'Plain line', () => _restyle(BridgeLineStyle.plain)),
        (
          LucideIcons.heading3,
          'Heading',
          () => _restyle(BridgeLineStyle.heading),
        ),
        (
          LucideIcons.sigma,
          'Subtotal',
          () => _restyle(BridgeLineStyle.subtotal),
        ),
        (LucideIcons.equal, 'Total', () => _restyle(BridgeLineStyle.total)),
      ],
      items: [(LucideIcons.trash, 'Delete line', widget.remove)],
    );
    final label = TextField(
      controller: _label,
      focusNode: _labelFocus,
      style: text,
      onSubmitted: (_) => heading ? null : widget.onEdit(),
      decoration: InputDecoration.collapsed(
        hintText: heading ? 'Heading' : 'Label',
        hintStyle: text.copyWith(color: ws.textFaint),
      ),
    );
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Container(
        height: heading ? 28 : lineHeight,
        padding: EdgeInsets.only(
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
              if (widget.editing)
                Expanded(
                  child: FormulaField(
                    formula: _line.formula,
                    names: _line.references,
                    known: widget.known,
                    linked: widget.linked,
                    onCommit: (formula) => _set(formula: formula),
                    onDone: widget.onDone,
                  ),
                )
              else ...[
                if (_hovered && isComputed(_line.formula))
                  Flexible(
                    child: Text(
                      '= ${namedFormula(_line.formula, _line.references)}',
                      overflow: TextOverflow.ellipsis,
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
    return GestureDetector(
      key: ValueKey('value ${_line.id}'),
      behavior: HitTestBehavior.opaque,
      onTap: widget.onEdit,
      child: SizedBox(
        width: valueWidth,
        child: Text(
          empty && _hovered ? 'Value' : _line.value,
          textAlign: TextAlign.right,
          overflow: TextOverflow.ellipsis,
          style: text.copyWith(
            color: _line.kind == BridgeValueKind.error
                ? ws.danger
                : empty
                ? ws.textFaint
                : null,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ),
    );
  }
}

class _AddLine extends StatelessWidget {
  const _AddLine({required this.onAdd});

  final VoidCallback onAdd;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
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
      ),
    );
  }
}
