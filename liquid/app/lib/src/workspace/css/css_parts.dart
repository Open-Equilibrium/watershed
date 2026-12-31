import 'dart:math' as math;

import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_kinds.dart';
import 'css_fields.dart';
import 'css_input.dart';
import 'css_layers.dart';
import 'css_names.dart';
import 'css_notes.dart';
import 'css_pickers.dart';
import 'css_render.dart';
import 'css_scene.dart';
import 'css_table.dart';
import 'css_table_words.dart';
import 'css_value.dart';
import 'css_words.dart';

final class SceneParts(final Scene scene, final CssInput input) {
  final _order = Map<Box, int>.identity();
  Names? _names;

  List<Widget> build() {
    final all = scene.root!.all.toList();
    final semantics = SemanticsBinding.instance.semanticsEnabled;
    final names = _names = semantics ? Names(scene.root!.origin, all) : null;
    _order
      ..clear()
      ..addEntries([
        for (final (index, box) in all.indexed) MapEntry(box, index),
      ]);
    return [
      for (final box in scene.widgetBoxes)
        ScenePart(
          key: ValueKey(('widget', box.token)),
          box: box,
          content: true,
          child: _reachable(
            box,
            CssNote(
              box: box,
              note: input.note,
              child: CssField(
                box: box,
                name: names?.of(box),
                input: input,
                shaper: scene.measure.shaper,
              ),
            ),
          ),
        ),
      for (final box in all)
        if (input.focusable(box) && !box.isField) _focusTarget(box),
      if (names != null) ..._spoken(names),
    ];
  }

  Widget _reachable(Box box, Widget child) {
    input.focusOf(box).skipTraversal = number(box.props['tabIndex']) < 0;
    return ExcludeFocus(
      excluding: !input.focusable(box),
      child: ExcludeSemantics(
        excluding: !scene.open(box) || !box.visible || unspoken(box),
        child: _inTurn(box, _inOrder(box, child)),
      ),
    );
  }

  Widget _inTurn(Box box, Widget child) => FocusTraversalOrder(
    order: NumericFocusOrder(input.turnOf(box).toDouble()),
    child: child,
  );

  Widget _inOrder(Box box, Widget child) => Semantics(
    sortKey: OrdinalSortKey((_order[box] ?? 0).toDouble()),
    child: child,
  );

  List<Widget> _spoken(Names names) {
    final parts = <Widget>[];
    GridCell? last;
    void say(Box box, Widget words) => parts.add(
      ScenePart(
        key: ValueKey(('said', parts.length)),
        box: box,
        child: _inOrder(box, words),
      ),
    );
    bool off(Box box) => box.inert && (box.presses || CssPicker.fits(box));
    bool acts(Box box) =>
        box.isField || off(box) || input.focusable(box) && !isRegion(box);
    bool separate(Box box) => acts(box) || _value(box) != null;
    void visit(Box box) {
      if (unspoken(box)) return;
      final seen = box.visible;
      final named = seen ? names.called(box) : null;
      if (input.focusable(box) && isRegion(box)) {
        box.children.forEach(visit);
        return;
      }
      if (off(box) && seen) return say(box, _control(box, names.of(box)));
      if (acts(box)) return;
      if (seen && box.tag == 'mfrac' && !box.all.any(acts)) {
        say(box, Semantics(container: true, label: named ?? wordsOf(box)));
        return;
      }
      if (tableWords(box) case final words? when seen) {
        say(box, Semantics(container: true, label: words));
        box.children.forEach(visit);
        return;
      }
      final value = seen ? _value(box) : null;
      final pictured = const {
        'img',
        'svg',
        'canvas',
        'progress',
        'meter',
      }.contains(box.tag);
      if (pictured || value != null || named != null && box.id != null) {
        if (named != null || value != null) {
          say(
            box,
            Semantics(
              image: pictured,
              container: true,
              label: named,
              value: value,
            ),
          );
        }
        if (pictured || box.props['role'] == 'img') return;
      }
      if (box.isText) {
        final heading = box.parent!.heading;
        final live = box.parent!.props['aria-live'] != null;
        final plain = [
          for (final piece in box.pieces!)
            if (piece.holds && piece.host.all.any(separate))
              ' '
            else
              spokenOf(piece),
        ].join().trim();
        if (plain.isNotEmpty) {
          final cell = cellOf(box);
          final column = cell == last ? null : columnWords(cell);
          last = cell;
          say(
            box,
            Semantics(
              container: true,
              header: heading,
              liveRegion: live,
              hint: _sorted(cell),
              label: [?column, plain].join(', '),
            ),
          );
        }
        box.children.where((child) => child.all.any(separate)).forEach(visit);
        return;
      }
      box.children.forEach(visit);
    }

    visit(scene.modal ?? scene.root!);
    return parts;
  }

  String? _value(Box box) {
    final props = box.props;
    if (CssPicker.fits(box)) return '${props['value'] ?? ''}';
    if (box.word('aria-valuetext')?.trim() case final text? when text != '') {
      return text;
    }
    final gauge = box.tag == 'meter' || box.tag == 'progress';
    final aria = gauge ? '' : 'aria-value';
    final given = double.tryParse(
      '${props[gauge ? 'value' : 'aria-valuenow']}',
    );
    if (given == null || given.isNaN) return null;
    final least = number(props['${aria}min'], gauge ? 0 : -double.maxFinite);
    final most = number(props['${aria}max'], gauge ? 1 : double.maxFinite);
    final value = given.clamp(least, math.max(least, most));
    return '$value'.replaceFirst(RegExp(r'\.0$'), '');
  }

  String? _sorted(GridCell? cell) => switch (cell?.box.props['aria-sort']) {
    'ascending' => 'Sorted ascending',
    'descending' => 'Sorted descending',
    _ => null,
  };

  String? _hint(Box box) {
    final cell = cellOf(box);
    final current = switch (box.props['aria-current']) {
      null || false || 'false' || '' => null,
      'page' => 'Current page',
      'step' => 'Current step',
      'date' => 'Current date',
      _ => 'Current',
    };
    final words = [?columnWords(cell), ?_sorted(cell), ?current];
    return words.isEmpty ? null : words.join(', ');
  }

  Widget _control(
    Box box,
    String name, {
    bool region = false,
    VoidCallback? onTap,
    Widget? child,
  }) {
    final role = box.tag == 'input' ? null : box.props['role'];
    final checked = box.props['aria-checked'].toString();
    final single = role == 'radio' || role == 'menuitemradio';
    final ticks = single || role == 'checkbox' || role == 'menuitemcheckbox';
    return Semantics(
      container: true,
      sortKey: OrdinalSortKey((_order[box] ?? 0).toDouble()),
      button:
          !region &&
          !box.links &&
          !box.isMoment &&
          !ticks &&
          role != 'switch' &&
          role != 'slider',
      slider: role == 'slider',
      selected: bool.tryParse('${box.props['aria-selected']}'),
      checked: ticks ? checked == 'true' : null,
      mixed: ticks && !single ? checked == 'mixed' : null,
      inMutuallyExclusiveGroup: single,
      textField: box.isMoment,
      readOnly: box.isMoment ? box.props['readOnly'] == true : null,
      link: box.links,
      expanded: bool.tryParse('${box.props['aria-expanded']}'),
      toggled: switch (role) {
        'switch' => checked == 'true',
        _ when ticks => null,
        _ => bool.tryParse('${box.props['aria-pressed']}'),
      },
      enabled: region ? null : !box.disabled,
      label: name,
      hint: _hint(box),
      value: _value(box),
      onTap: onTap,
      child: child,
    );
  }

  Widget _focusTarget(Box box) {
    final region = isRegion(box);
    final name =
        (region ? _names?.called(box) ?? box.word('title') : _names?.of(box)) ??
        '';
    final silent = region && name.isEmpty;
    final focus = Focus(
      focusNode: input.focusOf(box),
      skipTraversal: number(box.props['tabIndex']) < 0 || box.isLayer,
      includeSemantics: !silent,
      onFocusChange: (on) => input.focused(box, on: on),
      child: const SizedBox.expand(),
    );
    return ScenePart(
      key: ValueKey(('focus', box.token)),
      box: box,
      child: _inTurn(
        box,
        silent
            ? focus
            : _control(
                box,
                name,
                region: region,
                onTap: region
                    ? null
                    : box.isMoment
                    ? () {
                        input.focusOf(box).requestFocus();
                        input.openers[box.token]?.call();
                      }
                    : () =>
                          input.click(box, box.global + box.size.center(.zero)),
                child: CssPicker.fits(box)
                    ? CssNote(
                        box: box,
                        note: input.note,
                        child: CssPicker(box: box, input: input, child: focus),
                      )
                    : box.kind == 'list'
                    ? CssNote(box: box, note: input.note, child: focus)
                    : focus,
              ),
      ),
    );
  }
}
