import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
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
  final FormulaText? input,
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
  late final _text = widget.input ?? own(FormulaText());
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
  int _chosen = 0;
  bool _done = false;
  late final String _loaded;
  Future<void>? _inFlight;

  @override
  void initState() {
    super.initState();
    final (text, chips) = editable(
      widget.formula,
      widget.names,
      always: widget.always,
    );
    _loaded = text;
    _text.always = widget.always;
    if (widget.input == null) _text.load(text, chips);
    listen(_text, _typed);
    afterBuild(() {
      _focus.requestFocus();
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

  void _typed() {
    final word = _text.word;
    final next = word == null
        ? const <Suggestion>[]
        : word.startsWith('.')
        ? _linked(word)
        : suggestionsFor(word, widget.known());
    final same =
        next.length == _suggestions.length &&
        next.indexed.every(
          (item) => _suggestions[item.$1].name == item.$2.name,
        );
    if (same) return;
    setState(() {
      _suggestions = next;
      _chosen = 0;
    });
    next.isEmpty ? _menu.hide() : _menu.show();
  }

  List<Suggestion> _linked(String word) {
    final token = _text.linked?.token;
    final known = token == null ? null : widget.linked?.call(token);
    return known == null ? const [] : suggestionsFor(word.substring(1), known);
  }

  Future<void> _commit() =>
      _inFlight ??= _save().whenComplete(() => _inFlight = null);

  Future<void> _save() async {
    if (_text.text == _loaded) return _finish();
    final formula = storedFormula(
      _text.text,
      _text.chips,
      always: widget.always,
      literal: isLiteral(widget.formula),
    );
    if (formula == widget.formula.trim()) return _finish();
    try {
      await widget.onCommit(formula);
      _finish();
    } on Object catch (_) {
      if (mounted && !_focus.hasFocus) _finish();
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
      _take(_suggestions[_chosen]);
    } else if (key == .enter && count == 0) {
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
      height: WsMetrics.rowMenu * _suggestions.length + 2 * WsMetrics.space1,
      menu: (_) => _list(ws),
      child: Container(
        height: 26,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        alignment: .centerLeft,
        decoration: roundedBox(ws.card, border: ws.accent, width: 1.5),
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
    );
  }

  Picker get _choices => Picker(
    count: _suggestions.length,
    chosen: _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: (index) => _take(_suggestions[index]),
    width: 280,
  );

  Widget _list(WsPalette ws) => _choices.menu((index, take) {
    final suggestion = _suggestions[index];
    return MenuRow(
      icon: suggestion.reference == null
          ? LucideIcons.functionSquare
          : LucideIcons.hash,
      label: suggestion.name,
      trailing: Text(suggestion.detail, style: smallStyle(ws.textFaint)),
      onTap: take,
    );
  }, framed: true);
}
