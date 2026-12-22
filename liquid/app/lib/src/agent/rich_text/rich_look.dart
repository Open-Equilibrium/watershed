import 'dart:async';
import 'dart:math';

import 'package:flutter/material.dart';

import '../../editing/line_field.dart';
import '../../editing/line_list.dart';
import '../../editing/line_look.dart';
import '../../editing/lines.dart';
import '../../editing/prose_direction.dart';
import '../../highlight.dart';
import '../../theme/icons.dart';
import '../../theme/look.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../../workspace/inline_math.dart' show inlineMath;
import '../../workspace/language_picker.dart';
import 'inline_markdown.dart';
import 'markdown_lines.dart';
import 'code_fences.dart';
import 'prompt_chips.dart';
import 'rich_draft.dart';

part 'rich_frames.dart';

const _coloredAtOnce = 2000;
const _coloredAtMost = 20000;
const _colorsLater = Duration(milliseconds: 300);

typedef ChipBuilder = Widget Function(
  PromptChip chip,
  String source, {
  required bool leads,
});

class RichLook {
  RichLook(this.draft, {required this.changed});

  final RichDraft draft;
  final VoidCallback changed;
  late TextStyle _style;
  late WsPalette _ws;
  late Look _look;
  late TextStyle _mono;
  late BuildContext _context;
  late TextEditingValue _value;
  late ChipBuilder _chip;
  var _unit = 1.0;
  final _frames = <Object, Widget Function(Widget text)>{};
  final _chips = <(String, bool), Widget>{};
  final _colors = <int, _Colors>{};
  Timer? _later;
  String? _directed;
  var _mixed = false;

  void dispose() => _later?.cancel();

  void prepare(
    BuildContext context, {
    required TextStyle style,
    required TextEditingValue value,
    required ChipBuilder chip,
  }) {
    final ws = context.ws;
    if (_chips.isNotEmpty && _chips.length > 200) _chips.clear();
    _context = context;
    _style = style;
    _ws = ws;
    _look = context.look;
    _mono = codeStyle(context);
    _value = value;
    _chip = chip;
    _unit = (style.fontSize ?? WsMetrics.fsUi) / WsMetrics.fsUi;
  }

  void restyled() {
    _frames.clear();
    _chips.clear();
    _colors.clear();
  }

  Widget Function(Widget text) _frame(
    Object key,
    Widget Function(Widget text) build,
  ) => _frames[key] ??= build;

  LineLook of(int line, Lines lines) {
    final kinds = draft.kinds;
    final now = kinds[line];
    final text = lines.shown(line);
    final gap = _gapAbove(line, lines);
    final direction = _direction(line, lines);
    final padding = EdgeInsets.only(top: gap);
    switch (now.kind) {
      case LineKind.opening || LineKind.code || LineKind.closing:
        return _code(line, lines, padding);
      case LineKind.rule:
        return LineLook(
          caret: false,
          padding: padding,
          frame: _frame('rule', (_) => const _Rule()),
        );
      case LineKind.prose when kinds.separates(line, lines):
        return LineLook(
          caret: false,
          frame: _frame('separator', (_) => const SizedBox.shrink()),
        );
      case LineKind.prose:
        return LineLook(
          pieces: _inline(line, lines, 0),
          padding: padding,
          direction: direction,
        );
      case LineKind.heading:
        final level = now.level;
        final size = [20.0, 18.0, 16.0, 14.0, 14.0, 14.0][level - 1] * _unit;
        return LineLook(
          pieces: [
            LinePiece.hidden(now.lead),
            ..._inline(line, lines, now.lead),
          ],
          lead: now.lead,
          padding: padding,
          direction: direction,
          style: TextStyle(
            fontSize: size,
            fontWeight: WsMetrics.fwSemibold,
            color: level == 6 ? _ws.textMuted : null,
          ),
        );
      case LineKind.quote:
        return LineLook(
          pieces: [
            LinePiece.hidden(now.lead),
            ..._inline(line, lines, now.lead),
          ],
          lead: now.lead,
          padding: padding,
          direction: direction,
          frame: _frame('quote', (text) => _Quote(child: text)),
        );
      case LineKind.bullet || LineKind.ordered || LineKind.task:
        final depth = _depth(line);
        final item = (
          kind: now.kind,
          depth: depth,
          marker: now.marker,
          checked: now.checked,
        );
        return LineLook(
          pieces: [
            if (now.lead > 0) LinePiece.hidden(min(now.lead, text.length)),
            ..._inline(line, lines, now.lead),
          ],
          lead: now.lead,
          padding: padding,
          direction: direction,
          frame: _frame(
            item,
            (text) => _Item(
              kind: item.kind,
              depth: item.depth,
              marker: item.marker,
              checked: item.checked,
              style: _style,
              child: text,
            ),
          ),
        );
    }
  }

  int _depth(int line) {
    final kinds = draft.kinds;
    var start = kinds[line].start;
    var depth = 0;
    for (var at = line - 1; at >= 0 && start > 0 && kinds[at].list; at--) {
      if (kinds[at].start < start) {
        start = kinds[at].start;
        depth++;
      }
    }
    return min(depth, 8);
  }

  double _gapAbove(int line, Lines lines) {
    final kinds = draft.kinds;
    var above = line - 1;
    if (above >= 0 && kinds.separates(above, lines)) above--;
    if (above < 0) return 0;
    final (now, before) = (kinds[line], kinds[above]);
    if (now.list && before.list ||
        now.kind == LineKind.quote && before.kind == LineKind.quote ||
        now.kind == LineKind.code ||
        now.kind == LineKind.closing) {
      return 0;
    }
    double margin(MarkdownLine line, {required bool top}) =>
        switch (line.kind) {
          LineKind.prose => 0,
          LineKind.heading => top ? 20 : 8,
          _ => 10,
        };
    return max(margin(before, top: false), margin(now, top: true)) * _unit;
  }

  TextDirection? _direction(int line, Lines lines) {
    if (_directed != lines.text) {
      _directed = lines.text;
      _mixed = hasRightToLeft(lines.text);
    }
    if (!_mixed) return null;
    final kinds = draft.kinds;
    bool block(int a, int b) =>
        kinds[a].list && kinds[b].list ||
        kinds[a].kind == LineKind.quote && kinds[b].kind == LineKind.quote;
    for (var at = line; at >= 0; at--) {
      if (kinds[at].inCode) continue;
      var first = at;
      while (first > 0 && block(first - 1, at)) {
        first--;
      }
      var last = at;
      while (last + 1 < lines.count && block(last + 1, at)) {
        last++;
      }
      final found = proseDirection(
        [
          for (var part = first; part <= last; part++)
            _prose(
              lines
                  .shown(part)
                  .substring(min(kinds[part].lead, lines.shown(part).length)),
            ),
        ].join(' '),
      );
      if (found != null) return found;
      at = first;
    }
    return null;
  }

  static final _codeInProse = RegExp('`[^`]*`');

  static String _prose(String text) => text.replaceAll(_codeInProse, ' ');

  LineLook _code(int line, Lines lines, EdgeInsets padding) {
    final kinds = draft.kinds;
    final now = kinds[line];
    final block = kinds.blockAt(line);
    if (block == null) return LineLook(style: _mono, padding: padding);
    final (:first, :last, :closed) = block;
    switch (now.kind) {
      case LineKind.opening:
        final language =
            MarkdownLine.opening(lines.shown(line))?.info.trim() ?? '';
        return LineLook(
          caret: false,
          padding: padding,
          frame: _frame((
            'code',
            language,
          ), (_) => _CodeHeader(language: language, draft: draft)),
        );
      case LineKind.closing:
        return LineLook(
          caret: false,
          frame: _frame('code end', (_) => const _CodeEnd()),
        );
      default:
        final end = !closed && line == last;
        return LineLook(
          pieces: _colorsOf(
            first,
            last,
            closed,
            lines,
          ).of(line - first - 1, lines.shown(line)),
          direction: TextDirection.ltr,
          style: _mono,
          frame: _frame((
            'code',
            end,
          ), (text) => _CodeLine(end: end, child: text)),
        );
    }
  }

  _Colors _colorsOf(int first, int last, bool closed, Lines lines) {
    final from = lines.startOf(first + 1);
    final to = lines.endOf(closed ? last - 1 : last);
    final language = switch (MarkdownLine.opening(lines.shown(first))?.info
        .trim()
        .toLowerCase()) {
      null || '' => '',
      final named =>
        languageOf('x.$named').isEmpty ? named : languageOf('x.$named'),
    };
    final found = _colors[first];
    if (found != null &&
        found.language == language &&
        found.length == to - from &&
        lines.text.startsWith(found.code, from)) {
      return found;
    }
    if (found != null &&
        found.language == language &&
        to - from > _coloredAtOnce) {
      _later?.cancel();
      _later = Timer(_colorsLater, () {
        _colors.clear();
        changed();
      });
      return found;
    }
    if (_colors.length > 20) _colors.clear();
    final code = lines.text.substring(from, to);
    return _colors[first] = _Colors(
      code,
      language,
      code.length > _coloredAtMost
          ? const []
          : _coloredLines(highlight(_context, code, language: language)),
    );
  }

  static List<List<LinePiece>> _coloredLines(TextSpan code) {
    final lines = [<LinePiece>[]];
    for (final span in code.children ?? const <InlineSpan>[]) {
      final TextSpan(:text, :style) = span as TextSpan;
      for (final (index, part) in (text ?? '').split('\n').indexed) {
        if (index > 0) lines.add([]);
        if (part.isNotEmpty) lines.last.add(LinePiece(part.length, style));
      }
    }
    return lines;
  }

  List<LinePiece> _inline(int line, Lines lines, int lead) {
    final text = lines.shown(line);
    if (lead >= text.length) return const [];
    final content = text.substring(lead);
    final chips = [
      for (final chip in draft.chipsOf(line))
        if (chip.start >= lead) chip,
    ];
    final whole = [
      for (final chip in chips)
        (start: chip.start - lead, end: chip.end - lead),
      if (content.contains(r'$'))
        for (final match in inlineMath.allMatches(content))
          (start: match.start, end: match.end),
    ];
    final pieces = inlineMarkdown(content, whole);
    if (chips.isEmpty && pieces.length == 1 && pieces.single.marks.isEmpty) {
      return const [];
    }
    final looks = <LinePiece>[];
    var next = 0;
    void put(int start, int end, TextStyle? style) {
      var at = start;
      while (at < end) {
        while (next < chips.length && chips[next].end - lead <= at) {
          next++;
        }
        final chip = next < chips.length ? chips[next] : null;
        final from = chip == null ? end : max(at, chip.start - lead);
        if (from > at) {
          looks.add(LinePiece(min(from, end) - at, style));
          at = min(from, end);
          continue;
        }
        final source = text.substring(chip!.start, chip.end);
        final leads = _leads(lines, line, chip);
        looks.add(
          LinePiece.chip(
            chip.end - chip.start,
            _chips[(source, leads)] ??= _chip(chip, source, leads: leads),
          ),
        );
        at = chip.end - lead;
      }
    }

    final selection = _value.selection;
    final base = lines.startOf(line) + lead;
    bool touched(int from, int to) =>
        selection.isValid &&
        (selection.isCollapsed
            ? from <= selection.start - base && selection.start - base <= to
            : selection.start - base < to && selection.end - base > from);
    for (var index = 0; index < pieces.length;) {
      if (pieces[index].marks.isEmpty) {
        put(pieces[index].start, pieces[index].end, null);
        index++;
        continue;
      }
      final from = index == 0 ? 0 : pieces[index - 1].end;
      var end = index;
      while (end < pieces.length && pieces[end].marks.isNotEmpty) {
        end++;
      }
      final to = end == pieces.length ? content.length : pieces[end].start;
      final shown = touched(from, to);
      var at = from;
      void delimiter(int until) {
        if (until <= at) return;
        looks.add(
          shown
              ? LinePiece(until - at, _delimiter)
              : LinePiece.hidden(until - at),
        );
      }

      for (; index < end; index++) {
        final piece = pieces[index];
        delimiter(piece.start);
        put(piece.start, piece.end, _marked(piece.marks));
        at = piece.end;
      }
      delimiter(to);
    }
    return looks;
  }

  static final _word = RegExp(r'\S+');

  static bool _leads(Lines lines, int line, PromptChip chip) {
    final start = lines.startOf(line);
    final first = _word.firstMatch(lines.text);
    return first?.start == start + chip.start && first?.end == start + chip.end;
  }

  TextStyle get _delimiter => TextStyle(
    color: _ws.textMuted.withValues(alpha: 0.75),
    fontWeight: WsMetrics.fwRegular,
  );

  TextStyle _marked(Set<InlineMark> marks) {
    final code = marks.contains(InlineMark.code);
    return TextStyle(
      fontWeight: marks.contains(InlineMark.bold) ? WsMetrics.fwSemibold : null,
      fontStyle: marks.contains(InlineMark.italic) ? FontStyle.italic : null,
      decoration: marks.contains(InlineMark.strike)
          ? TextDecoration.lineThrough
          : null,
      fontFamily: code ? _look.codeFonts.first : null,
      fontFamilyFallback: code ? _look.codeFonts : null,
      fontSize: code ? (_style.fontSize ?? WsMetrics.fsUi) * 0.92 : null,
      backgroundColor: code ? _ws.subtle : null,
    );
  }
}

class _Colors {
  _Colors(this.code, this.language, this.lines);

  final String code;
  final String language;
  final List<List<LinePiece>> lines;

  int get length => code.length;
  late final _texts = code.split('\n');

  List<LinePiece> of(int line, String text) {
    if (line < lines.length && _texts[line] == text) return lines[line];
    final at = _byText[text];
    return at == null ? const [] : lines[at];
  }

  late final _byText = {
    for (final (index, _) in lines.indexed) _texts[index]: index,
  };
}
