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
import 'pending_values.dart';
import 'region.dart';
import '../owns.dart';

const formulaHint = 'A value, or = and a formula';

class const FormulaField({
  super.key,
  required final String formula,
  final FormulaText Function()? input,
  final DraftTarget? target,
  final bool submit = false,
  required final Finishing finishing,
  final bool saveOnDispose = false,
  required final List<String?> names,
  required final List<Suggestion> Function() known,
  required final Future<void> Function(String formula, int version) onCommit,
  required final VoidCallback onDone,
  final List<Suggestion>? Function(String token)? linked,
  final bool always = false,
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
  (String, List<Reference>)? _loaded;
  late final _pending = widget.target?.pending;
  late int _version;
  UnsentText? _draft;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_loaded != null) return;
    _numbers = numbersIn(context)..turnOffGrouping();
    final (text, chips) = editable(
      widget.formula,
      widget.names,
      numbers: _numbers,
      always: widget.always,
    );
    _version = widget.target?.version ?? 0;
    _loaded = (text, chips);
    _text.always = widget.always;
    final target = widget.target;
    final held = _draft = target?.pending.refusedAt(target.id);
    if (widget.input == null) {
      _text.load(held?.text ?? text, held?.from as List<Reference>? ?? chips);
    }
    listen(_text, _typed);
    afterBuild(() {
      _focus.requestFocus();
      if (widget.input != null || held != null || isComputed(widget.formula)) {
        _typed();
      }
      if (widget.submit) _submit();
    });
  }

  bool _matches((String, List<Reference>) edit) {
    final (text, chips) = edit;
    return _text.text == text &&
        _text.chips.length == chips.length &&
        chips.indexed.every(
          (item) => item.$2.token == _text.chips[item.$1].token,
        );
  }

  bool _holds(UnsentText draft) =>
      _matches((draft.text, draft.from as List<Reference>));

  @override
  void dispose() {
    if (widget.saveOnDispose && !_matches(_loaded!)) _submit();
    super.dispose();
  }

  void _submit() {
    if (_draft case final draft? when _holds(draft)) return;
    unawaited(_save());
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

  Future<void> _save() async {
    final edit = (_text.text, _text.chips);
    _version = _draft?.revision ?? _version;
    final saving = _draft?.refusal == null ? _draft : null;
    if (saving != null && _holds(saving)) return;
    if (saving == null && _matches(_loaded!)) return _finish();
    final (formula, issue) = _read(widget.known());
    if (saving == null && formula == widget.formula.trim()) return _finish();
    _clearDraft();
    final draft = _draft = UnsentText(
      widget.target?.id ?? draftAt(''),
      edit.$1,
      from: edit.$2,
      revision: _version,
    );
    _pending?.drafts.add(draft);
    if (formula == null) {
      draft.refusal = issue;
      return;
    }
    try {
      await widget.onCommit(formula, _version);
      if (_draft != draft) return;
      _clearDraft();
      _loaded = edit;
      if (mounted && _matches(edit)) _finish();
    } on Object catch (error) {
      draft.refusal = messageOf(error);
      draft.revision = await _pending?.readRevision().onError(
        (_, _) => _version,
      );
      if (!mounted || _draft != draft || !_matches(edit)) return;
      setState(() {
        _invalid = true;
        _issue = draft.refusal;
      });
      _menu.hide();
    }
  }

  void _clearDraft() {
    _pending?.drafts.remove(_draft);
    _draft = null;
  }

  void _finish() {
    _loaded = (_text.text, _text.chips);
    _clearDraft();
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
      unawaited(_save());
      widget.onBack?.call();
    } else if (key == .escape && count > 0) {
      setState(() => _suggestions = const []);
      _menu.hide();
    } else if (key == .escape) {
      _finish();
      widget.onBack?.call();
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
      menu: (_) => inTapGroups(
        context,
        formulaMenu(_choices, _suggestions, _issue, ws: ws),
      ),
      child: Container(
        height: 26,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        alignment: .centerLeft,
        decoration: roundedBox(ws.card, border: ws.accent, width: 1.5),
        child: Row(
          children: [
            Expanded(
              child: TextField(
                contextMenuBuilder: fieldToolbar,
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
}

Widget formulaMenu(
  Picker picker,
  List<Suggestion> items,
  String? problem, {
  WsPalette? ws,
  Object? reset,
}) => picker.menu(
  (index, take) {
    final suggestion = items[index];
    return MenuRow(
      icon: suggestion.reference == null
          ? LucideIcons.functionSquare
          : LucideIcons.hash,
      label: suggestion.name,
      detail: ws == null ? suggestion.detail : null,
      trailing: ws == null
          ? null
          : Text(suggestion.detail, style: smallStyle(ws.textFaint)),
      onTap: take,
    );
  },
  framed: true,
  top: [if (problem != null) MenuHeading(problem)],
  resetOn: reset,
);
