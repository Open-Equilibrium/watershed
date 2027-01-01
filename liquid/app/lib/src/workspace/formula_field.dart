import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../after_build.dart';
import '../controls.dart';
import '../text.dart' show messageOf;
import 'cell_values.dart';
import 'table_cells.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../finishing.dart';
import 'formula_text.dart';
import '../owns.dart';

const formulaHint = 'A value, or = and a formula';

class const FormulaField({
  super.key,
  required final String formula,
  final FormulaText Function()? input,
  final bool submit = false,
  required final Finishing finishing,
  final bool saveOnDispose = false,
  required final List<String?> names,
  required final List<Suggestion> Function() known,
  required final Future<void> Function(String formula) onCommit,
  required final VoidCallback onDone,
  final List<Suggestion>? Function(String token)? linked,
  final bool always = false,
  final VoidCallback? onSpace,
  final VoidCallback? onBack,
}) extends StatefulWidget {
  @override
  State<FormulaField> createState() => _FormulaFieldState();
}

class _FormulaFieldState() extends State<FormulaField> with Owns {
  late final _text = widget.input?.call() ?? own(FormulaText());
  late final _focus = own(
    SaveOnBlur(
      debugLabel: 'Formula',
      onKeyEvent: (_, event) => _key(event),
      finishing: widget.finishing,
      save: _submit,
    ),
  );
  final _menu = OverlayPortalController();
  List<Suggestion> _suggestions = const [];
  int? _chosen;
  String? _issue;
  bool _invalid = false;
  late final NumberFormat _numbers;
  bool _done = false;
  String? _loaded;
  Future<void>? _inFlight;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_loaded != null) return;
    _numbers = NumberFormat.decimalPattern(numbersLocale(context));
    final (text, chips) = editable(
      widget.formula,
      widget.names,
      decimal: _numbers.symbols.DECIMAL_SEP,
      always: widget.always,
    );
    _loaded = text;
    _text.always = widget.always;
    if (widget.input == null) _text.load(text, chips);
    listen(_text, _typed);
    afterBuild(() {
      _focus.requestFocus();
      if (widget.input != null || isComputed(widget.formula)) _typed();
      if (widget.submit) _submit();
    });
  }

  @override
  void dispose() {
    if (widget.saveOnDispose && _text.text != _loaded) _submit();
    super.dispose();
  }

  void _submit() {
    if (!_done) unawaited(_commit());
  }

  (String?, String?) _read(List<Suggestion> known) {
    final typed = _text.text.trim();
    final literal = isLiteral(widget.formula);
    if (!widget.always &&
        !literal &&
        !typed.startsWith('=') &&
        typed.isNotEmpty) {
      final read = readNumber(null, _numbers, typed);
      if (read.number case final n?) {
        return (n.toString().replaceFirst(RegExp(r'\.0$'), ''), null);
      }
      if (read.tooPrecise || RegExp(r"^[-−+]?[\d.,'’\s]+%?$").hasMatch(typed)) {
        return (null, misfit(.number, typed));
      }
    }
    final formula = storedFormula(
      _text.text,
      _text.chips,
      always: widget.always,
      literal: literal,
    );
    return resolveNames(formula, known);
  }

  void _typed() {
    final known = widget.known();
    final (formula, issue) = _read(known);
    final word = _text.word;
    final next = word == null
        ? const <Suggestion>[]
        : word.startsWith('.')
        ? _linked(word)
        : suggestionsFor(word, known);
    final same =
        next.length == _suggestions.length &&
        next.indexed.every(
          (item) => _suggestions[item.$1].name == item.$2.name,
        );
    if (same && issue == _issue) return;
    setState(() {
      _suggestions = next;
      _issue = issue;
      _invalid = formula == null;
      _chosen = null;
    });
    _invalid || (next.isEmpty && issue == null) ? _menu.hide() : _menu.show();
  }

  List<Suggestion> _linked(String word) {
    final token = _text.linked?.token;
    final known = token == null ? null : widget.linked?.call(token);
    return known == null ? const [] : suggestionsFor(word.substring(1), known);
  }

  Future<void> _commit() =>
      _inFlight ??= _save().whenComplete(() => _inFlight = null);

  Future<void> _save() async {
    final draft = _text.text;
    if (draft == _loaded) return _finish();
    final (formula, _) = _read(widget.known());
    if (formula == null) return;
    if (formula == widget.formula.trim()) return _finish();
    try {
      await widget.onCommit(formula);
      _finish();
    } on Object catch (error) {
      if (!mounted || _done || _text.text != draft) return;
      setState(() {
        _invalid = true;
        _issue = messageOf(error);
      });
      _menu.hide();
    }
  }

  void _finish() {
    if (_done) return;
    _done = true;
    if (mounted) widget.onDone();
  }

  void _take(Suggestion suggestion) {
    _text.take(suggestion);
    setState(() => _suggestions = const []);
    _menu.hide();
  }

  KeyEventResult _key(KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return .ignored;
    }
    if (!_text.value.composing.isCollapsed) return .skipRemainingHandlers;
    final key = event.logicalKey;
    final count = _suggestions.length;
    if (count > 0 && key == .tab) {
      _take(_suggestions[_chosen ?? 0]);
    } else if (key == .enter && (count == 0 || _chosen == null)) {
      unawaited(_commit());
      widget.onBack?.call();
    } else if (key == .escape && count > 0) {
      setState(() => _suggestions = const []);
      _menu.hide();
    } else if (key == .escape) {
      _finish();
      widget.onBack?.call();
    } else if (key == .space && _text.text.isEmpty && widget.onSpace != null) {
      widget.onSpace!();
    } else {
      return _choices.key(event);
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return AnchoredMenu(
      controller: _menu,
      height:
          WsMetrics.rowMenu * (_suggestions.length + (_issue == null ? 0 : 1)) +
          2 * WsMetrics.space1,
      menu: (_) => _list(ws),
      child: Container(
        height: 26,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        alignment: .centerLeft,
        decoration: roundedBox(ws.card, border: ws.accent, width: 1.5),
        child: Row(
          children: [
            Expanded(
              child: TextField(
                controller: _text,
                selectAllOnFocus: widget.input == null ? null : false,
                focusNode: _focus,
                style: TextStyle(
                  fontFamily: WsMetrics.fontMono.first,
                  fontSize: WsMetrics.fsMono,
                  color: ws.text,
                ),
                decoration: .collapsed(
                  hintText: widget.always ? '= a formula' : formulaHint,
                ),
              ),
            ),
            if (_invalid)
              Flexible(child: OneLine(_issue!, compactStyle(ws.danger))),
          ],
        ),
      ),
    );
  }

  Picker get _choices => Picker(
    count: _suggestions.length,
    chosen: _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: (index) => _take(_suggestions[index]),
    width: 280,
  );

  Widget _list(WsPalette ws) => _choices.menu(
    (index, take) {
      final suggestion = _suggestions[index];
      return MenuRow(
        icon: suggestion.reference == null
            ? LucideIcons.functionSquare
            : LucideIcons.hash,
        label: suggestion.name,
        trailing: Text(suggestion.detail, style: smallStyle(ws.textFaint)),
        onTap: take,
      );
    },
    framed: true,
    top: [if (_issue case final issue?) MenuHeading(issue)],
  );
}
