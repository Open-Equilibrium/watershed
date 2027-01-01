import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import '../../editing/lines.dart';
import '../../editing/text_change.dart';
import '../../rust/api/section.dart';
import '../../random_hex.dart';
import '../../rust/api/workspace.dart';
import '../../rust/third_party/liquid_core.dart' show CalloutKind;
import '../../session/agents_state.dart' show HostAgent;
import '../lookup.dart';
import '../workspace_state.dart';

typedef AgentName = ({String host, String id, String key, String title});

String plainAgentName(String? title, String fallback) =>
    title == null ||
        title.trim().isEmpty ||
        title.contains(RegExp(r'[@\n\r]')) ||
        title.runes.length > 200
    ? fallback
    : title;

AgentName agentName(String target) {
  final parts = target.substring(6).split('/');
  return (
    host: parts[0],
    id: parts[1],
    key: parts[2],
    title: parts.skip(3).join('/'),
  );
}

HostAgent? localAgent(WorkspaceState state, String host, String id) {
  final agents = state.rowAgents;
  if (agents == null || agents.known.value?.host != host) return null;
  final session = agents.session;
  return session.agents.on(session.hostOf(null), (agent) => agent.id == id);
}

typedef Pos = ({int para, int offset});
typedef Selection = ({Pos base, Pos extent});
typedef Marks = Map<BridgeMarkKind, BridgeMark>;
typedef Span = ({BridgeMark mark, int start, int end});
typedef Run = ({int start, int end, Marks marks});

class PendingSectionValue(String source) extends BridgeMark {
  this : super(kind: .value, shown: '=$source');
  String? saved;

  String? expected(List<BridgeParagraph> stored, int at) {
    if (saved == null) return shown;
    for (final para in stored) {
      at--;
      for (final run in para.runs) {
        at -= run.text.length;
        if (at >= 0) continue;
        return run.marks.any((m) => m.formula == saved) ? '\uFFFC' : null;
      }
    }
    return null;
  }
}

typedef ValueRun = ({int para, int start, int end, String formula});
typedef LinkRun = ({int para, int start, int end, String url});
typedef _Held = ({int at, String gone, int came, Marks marks});

const _Held _nothing = (at: 0, gone: '', came: 0, marks: {});

const softBreak = '\u2028';

const growing = {
  BridgeMarkKind.bold,
  BridgeMarkKind.italic,
  BridgeMarkKind.strike,
};

int compare(Pos a, Pos b) =>
    a.para != b.para ? a.para - b.para : a.offset - b.offset;

BridgeTextStyle continued(BridgeTextStyle style) => switch (style) {
  .bullet || .numbered => style,
  .todo || .done => .todo,
  _ => .paragraph,
};

const maxIndent = 6;

bool listed(BridgeTextStyle style) =>
    style == .bullet || style == .numbered || style == .todo || style == .done;

class Para {
  Para([this.style = .paragraph, this.indent = 0, this.callout]);

  Para.of(BridgeParagraph paragraph)
    : id = paragraph.id,
      style = paragraph.style,
      indent = paragraph.indent,
      callout = paragraph.callout {
    for (final run in paragraph.runs) {
      write(run.text, run.marks);
    }
  }

  String id = '';
  BridgeTextStyle style;
  int indent;
  BridgeCallout? callout;
  String text = '';
  List<Span> marks = [];

  Marks marksAt(int offset) => {
    for (final span in marks)
      if (span.start <= offset && offset < span.end) span.mark.kind: span.mark,
  };

  Iterable<Run> runs(int from, int to) sync* {
    final cuts = {
      from,
      for (final span in marks) ...[span.start, span.end],
      to,
    }.where((at) => at >= from && at <= to).toList()..sort();
    Run? open;
    for (var i = 0; i + 1 < cuts.length; i++) {
      final marks = marksAt(cuts[i]);
      if (open != null && !mapEquals(open.marks, marks)) {
        yield open;
        open = null;
      }
      open = (start: open?.start ?? cuts[i], end: cuts[i + 1], marks: marks);
    }
    if (open != null) yield open;
  }

  List<Span> spansOf(BridgeMarkKind kind) {
    final spans = <Span>[];
    for (final (:start, :end, :marks) in runs(0, text.length)) {
      final mark = marks[kind];
      if (mark == null) continue;
      final last = spans.lastOrNull;
      if (last != null && last.end == start && last.mark == mark) {
        spans.last = (mark: mark, start: last.start, end: end);
      } else {
        spans.add((mark: mark, start: start, end: end));
      }
    }
    return spans;
  }

  BridgeMark _read(BridgeMark mark, WorkspaceState? workspace) {
    if (mark.kind != BridgeMarkKind.mention || workspace == null) return mark;
    final target = mark.url!;
    if (target.startsWith('agent:')) {
      final name = agentName(target);
      final shown = plainAgentName(
        localAgent(workspace, name.host, name.id)?.title,
        name.title,
      );
      return BridgeMark(kind: .mention, url: target, shown: shown);
    }
    final id = target.substring(5);
    return BridgeMark(
      kind: .mention,
      url: target,
      shown: target.startsWith('date:')
          ? id
          : workspace.areaOfPage(id) == null
          ? 'Deleted Page'
          : titled(workspace.titleOf(id)),
    );
  }

  String shown(WorkspaceState state) =>
      slice(0, text.length, workspace: state).runs.map((run) {
        final label = run.marks
            .where((mark) => mark.kind == .mention || mark.kind == .value)
            .firstOrNull
            ?.shown;
        return label == null ? run.text : run.text.replaceAll('\uFFFC', label);
      }).join();

  BridgeParagraph slice(
    int from,
    int to, {
    WorkspaceState? workspace,
    bool inCallout = true,
  }) => BridgeParagraph(
    id: id,
    style: style,
    indent: indent,
    callout: inCallout ? callout : null,
    runs: [
      for (final (:start, :end, :marks) in runs(from, to))
        BridgeRun(
          text: text.substring(start, end),
          marks: [for (final mark in marks.values) _read(mark, workspace)],
        ),
    ],
  );

  String get spokenChanges => [
    for (final (:start, :end, :marks) in runs(0, text.length))
      switch (text.substring(start, end)) {
        final shown when marks.containsKey(BridgeMarkKind.added) =>
          'added: $shown',
        final shown when marks.containsKey(BridgeMarkKind.removed) =>
          'removed: $shown',
        final shown => shown,
      },
  ].join();

  bool same(Para other) {
    if (other.text != text ||
        other.style != style ||
        other.indent != indent ||
        other.callout != callout) {
      return false;
    }
    final mine = runs(0, text.length).toList();
    final theirs = other.runs(0, text.length).toList();
    return mine.length == theirs.length &&
        mine.indexed.every((item) {
          final (:start, :end, :marks) = theirs[item.$1];
          return item.$2.start == start &&
              item.$2.end == end &&
              mapEquals(item.$2.marks, marks);
        });
  }

  Para tail(int from) => Para(style, indent, callout)
    ..text = text.substring(from)
    ..marks = [
      for (final (:mark, :start, :end) in marks)
        if (end > from)
          (mark: mark, start: start < from ? 0 : start - from, end: end - from),
    ];

  void cut(int from) {
    text = text.substring(0, from);
    marks = [
      for (final (:mark, :start, :end) in marks)
        if (start < from)
          (mark: mark, start: start, end: end < from ? end : from),
    ];
  }

  void write(String added, Iterable<BridgeMark> wanted) => join(
    Para()
      ..text = added
      ..marks = [
        if (added.isNotEmpty)
          for (final mark in wanted) (mark: mark, start: 0, end: added.length),
      ],
  );

  void join(Para next) {
    final by = text.length;
    for (final (:mark, :start, :end) in next.marks) {
      final open = start > 0
          ? -1
          : marks.indexWhere((span) => span.end == by && span.mark == mark);
      final from = open < 0 ? start + by : marks[open].start;
      final span = (mark: mark, start: from, end: end + by);
      open < 0 ? marks.add(span) : marks[open] = span;
    }
    text += next.text;
  }

  void unmark(BridgeMarkKind kind, int from, int to) => marks = [
    for (final span in marks)
      if (span.mark.kind != kind || span.end <= from || span.start >= to)
        span
      else ...[
        if (span.start < from) (mark: span.mark, start: span.start, end: from),
        if (span.end > to) (mark: span.mark, start: to, end: span.end),
      ],
  ];
}

BridgeSectionEdit edit(
  BridgeSectionEditKind kind, {
  required int at,
  int? end,
  String text = '',
  BridgeTextStyle style = .paragraph,
  Iterable<BridgeMark> marks = const [],
  int level = 0,
  BridgeCallout? callout,
}) => BridgeSectionEdit(
  kind: kind,
  at: at,
  end: end ?? at,
  text: text,
  style: style,
  marks: [...marks],
  level: level,
  callout: callout,
);

typedef ParagraphOutline = ({
  List<bool> hidden,
  List<int> numbers,
  List<bool> begins,
  List<bool> ends,
});

class SectionModel(
  List<BridgeParagraph> paragraphs, {
  required void Function(List<BridgeSectionEdit> edits) send,
}) extends ChangeNotifier {
  this {
    load(paragraphs);
  }

  final field = TextEditingController.fromValue(
    const TextEditingValue(selection: .collapsed(offset: 0)),
  );
  final void Function(List<BridgeSectionEdit> edits) _send = send;
  List<Para> paras = [Para()];
  _Held? _held;
  var _depth = 0;
  var _typing = false;
  var _quiet = false;
  var _writing = false;
  var _restyled = false;
  var _ended = false;
  String? _seen;
  ParagraphOutline? _outline;

  String? get spokenChanges {
    bool changed(Span span) =>
        span.mark.kind == .added || span.mark.kind == .removed;
    if (!paras.any((para) => para.marks.any(changed))) return null;
    return [for (final para in paras) para.spokenChanges].join('\n');
  }

  bool get writing => _writing;
  bool get holding => _held != null;

  void write(List<BridgeSectionEdit> edits) {
    if (_quiet) return;
    endComposition();
    _depth > 0 ? _gathered.addAll(edits) : _send(edits);
  }

  var _gathered = <BridgeSectionEdit>[];

  void endComposition() => change(() {
    if (_held != null) _ended = true;
    settle();
  });

  void _reshaped() {
    _restyled = true;
    _outline = null;
  }

  T change<T>(T Function() edits) {
    _depth++;
    try {
      return edits();
    } finally {
      if (--_depth == 0) {
        if (_gathered case final gathered when gathered.isNotEmpty) {
          _gathered = [];
          _send(gathered);
        }
        if (!_typing) show();
        _seen = field.text;
        if (_ended) _put(field.value.copyWith(composing: .empty));
        _ended = false;
        if (_restyled) {
          _restyled = false;
          notifyListeners();
        }
      }
    }
  }

  static String _shown(Iterable<Para> paras) =>
      paras.map((para) => para.text.replaceAll('\n', softBreak)).join('\n');

  void show() {
    final text = _shown(paras);
    if (text != field.text) _put(joined(field.text, field.value, text).value);
  }

  void _put(TextEditingValue value) {
    _writing = true;
    try {
      field.value = value;
    } finally {
      _writing = false;
    }
  }

  @override
  void dispose() {
    field.dispose();
    super.dispose();
  }

  void load(List<BridgeParagraph> paragraphs) {
    final next = [
      for (final paragraph in paragraphs) Para.of(paragraph),
      if (paragraphs.isEmpty) Para(),
    ];
    if (_held == null &&
        next.length == paras.length &&
        next.indexed.every((item) => item.$2.same(paras[item.$1]))) {
      for (final (index, para) in next.indexed) {
        paras[index].id = para.id;
      }
      return;
    }
    final held = _held;
    final (:at, :gone, :came, marks: _) = held ?? _nothing;
    final ids = [for (final para in paras) para.id]
      ..insertAll(this.at(at).para + 1, [
        for (final _ in '\n'.allMatches(gone)) '',
      ]);
    final (:value, change: mine) = joined(
      field.text.replaceRange(at, at + came, gone),
      field.value,
      _shown(next),
      change: (
        start: at,
        removed: gone,
        inserted: field.text.substring(at, at + came),
      ),
      ids: (ids, [for (final para in next) para.id]),
    );
    _held = null;
    change(() {
      paras = next;
      _reshaped();
      _put(value);
      if (held != null) typed(mine, held.marks, composing: true);
    });
  }

  void typed(TextChange change, Marks marks, {required bool composing}) {
    final (:start, :removed, :inserted) = change;
    final end = start + removed.length;
    if (_held case final held?
        when end < held.at || start > held.at + held.came) {
      settle();
    }
    final held = _held;
    final holds = (composing || held != null) && !inserted.contains('\n');
    if (!holds) settle();
    _typing = true;
    _quiet = holds;
    this.change(() {
      final a = at(start);
      var to = delete(a, at(end));
      for (final (index, line) in inserted.split('\n').indexed) {
        if (index > 0) to = split(to);
        to = insert(to, line, held?.marks ?? marks);
      }
    });
    _quiet = _typing = false;
    if (!holds) return;
    final from = held == null || start < held.at ? start : held.at;
    final gone = held?.gone ?? '';
    final came = held == null ? 0 : held.at - from + held.came;
    final before = held == null || start >= held.at
        ? ''
        : removed.substring(0, held.at - start);
    final after = held == null
        ? removed
        : end > held.at + held.came
        ? removed.substring(held.at + held.came - start)
        : '';
    _held = (
      at: from,
      gone: '$before$gone$after',
      came: came + after.length + inserted.length - removed.length,
      marks: held?.marks ?? marks,
    );
    if (!composing) settle();
  }

  void settle() {
    final held = _held;
    if (held == null) return;
    _held = null;
    final (:at, :gone, :came, :marks) = held;
    if (gone.isEmpty && came == 0) return;
    final text = _seen!.substring(at, at + came).replaceAll(softBreak, '\n');
    _send([
      if (gone.isNotEmpty) edit(.splice, at: at + 1, end: at + 1 + gone.length),
      if (text.isNotEmpty)
        edit(.insert, at: at + 1, text: text, marks: marks.values),
    ]);
  }

  int get length => flat(end(paras.length - 1));

  int flat(Pos at) {
    var units = 1 + at.offset;
    for (var i = 0; i < at.para; i++) {
      units += 1 + paras[i].text.length;
    }
    return units;
  }

  int marker(int para) => flat((para: para, offset: 0)) - 1;

  Pos at(int offset) {
    var left = offset;
    for (final (index, para) in paras.indexed) {
      if (left <= para.text.length) return (para: index, offset: left);
      left -= para.text.length + 1;
    }
    return end(paras.length - 1);
  }

  void unfold(int index) {
    while (hidden[index]) {
      restyle(hidden.lastIndexOf(false, index), .toggle);
    }
  }

  Pos end(int para) => (para: para, offset: paras[para].text.length);

  ValueRun? valueAt(Pos at) {
    if (at.offset < 0) return null;
    final formula = paras[at.para]
        .marksAt(at.offset)[BridgeMarkKind.value]
        ?.formula;
    return formula == null
        ? null
        : (
            para: at.para,
            start: at.offset,
            end: at.offset + 1,
            formula: formula,
          );
  }

  List<LinkRun> linksOf(int para) => [
    for (final (:mark, :start, :end) in paras[para].spansOf(.link))
      (para: para, start: start, end: end, url: mark.url!),
  ];

  LinkRun? linkAt(Pos at) =>
      linksOf(at.para)
          .where((link) => link.start <= at.offset && at.offset < link.end)
          .firstOrNull;

  Pos correct(TextRange range, String text, [Marks? local]) => change(() {
    final start = at(range.start);
    final para = paras[start.para];
    final marks = (local ?? para.marksAt(start.offset)).values;
    final rest = para.tail(start.offset + range.end - range.start);
    para
      ..cut(start.offset)
      ..write(text, marks)
      ..join(rest);
    final from = range.start + 1;
    final end = from + text.length;
    if (local == null) {
      write([
        edit(.splice, at: from, end: range.end + 1, text: text),
        edit(.clear, at: from, end: end),
        for (final mark in marks)
          edit(.mark, at: from, end: end, marks: [mark]),
      ]);
    }
    return (para: start.para, offset: start.offset + text.length);
  });

  Pos insert(Pos at, String text, Marks wanted) => change(() {
    if (text.isEmpty) return at;
    text = text.replaceAll(softBreak, '\n');
    final para = paras[at.para];
    final rest = para.tail(at.offset);
    para
      ..cut(at.offset)
      ..write(text, wanted.values)
      ..join(rest);
    write([edit(.insert, at: flat(at), text: text, marks: wanted.values)]);
    return (para: at.para, offset: at.offset + text.length);
  });

  Pos delete(Pos a, Pos b) => change(() {
    if (compare(a, b) > 0) (a, b) = (b, a);
    if (compare(a, b) == 0) return a;
    final gone = <BridgeSectionEdit>[];
    var stop = flat(b);
    for (final (i, start, end) in _parts(a, b).toList().reversed) {
      for (var j = end - 1; j >= start; j--) {
        if (paras[i].text[j] != '\uFFFC') continue;
        final mark = paras[i].marksAt(j)[BridgeMarkKind.value];
        if (mark is! PendingSectionValue) continue;
        final at = marker(i) + j + 1;
        if (stop > at + 1) gone.add(edit(.splice, at: at + 1, end: stop));
        gone.add(edit(.splice, at: at, end: at + 1, marks: [mark]));
        stop = at;
      }
    }
    if (stop > flat(a)) gone.add(edit(.splice, at: flat(a), end: stop));
    final tail = paras[b.para].tail(b.offset);
    paras[a.para]
      ..cut(a.offset)
      ..join(tail);
    if (b.para > a.para) {
      paras.removeRange(a.para + 1, b.para + 1);
      _reshaped();
    }
    write(gone);
    return a;
  });

  Pos split(Pos at, {BridgeTextStyle? style}) => change(() {
    final para = paras[at.para];
    final next = at.offset == 0
        ? BridgeTextStyle.paragraph
        : style ?? continued(para.style);
    final made = edit(.split, at: flat(at), style: next);
    if (at.offset == 0) {
      paras.insert(at.para, Para(next, para.indent, para.callout));
    } else {
      paras.insert(at.para + 1, para.tail(at.offset)..style = next);
      para.cut(at.offset);
    }
    _reshaped();
    write([made]);
    return (para: at.para + 1, offset: 0);
  });

  Pos tail() => change(() {
    final last = paras.length - 1;
    if (hidden[last]) {
      final made = edit(.append, at: length);
      paras.add(Para());
      _reshaped();
      write([made]);
      return (para: last + 1, offset: 0);
    }
    final at = end(last);
    final inside = paras[last].callout != null;
    if (at.offset == 0 && !inside) return at;
    final made = split(at, style: .paragraph);
    if (inside) setCallout(made.para, made.para, null);
    return made;
  });

  void cut(int para) => change(() {
    endComposition();
    if (para > 0) {
      paras.removeRange(para, paras.length);
    } else if (paras.length > 1) {
      paras.removeAt(0);
    } else {
      paras = [Para()];
    }
    _reshaped();
  });

  void indentTo(int index, int level) => change(() {
    final para = paras[index];
    if (para.indent == level) return;
    para.indent = level;
    write([edit(.indent, at: marker(index), level: level)]);
    _reshaped();
  });

  void restyle(int index, BridgeTextStyle style) => change(() {
    final para = paras[index];
    if (para.style == style) return;
    para.style = style;
    write([edit(.style, at: marker(index), style: style)]);
    _reshaped();
  });

  void callOut(int index, [CalloutKind kind = .note]) {
    if (paras[index].callout != null) return;
    setCallout(index, index, BridgeCallout(kind: kind, id: randomHex(16)));
  }

  void turnCallout(int index, CalloutKind? kind) {
    final callout = paras[index].callout;
    if (callout == null) return;
    final (first, last) = _calloutAt(index);
    final next = kind == null
        ? null
        : BridgeCallout(kind: kind, id: callout.id);
    setCallout(first, last, next);
  }

  bool holdsCallout(Pos a, Pos b) {
    if (paras[a.para].callout == null) return true;
    final (first, last) = _calloutAt(a.para);
    return b.para > last ||
        compare(a, (para: first, offset: 0)) == 0 && b == end(last);
  }

  (int, int) _calloutAt(int index) {
    final id = paras[index].callout?.id;
    bool outside(Para p) => p.callout?.id != id;
    final first = paras.lastIndexWhere(outside, index) + 1;
    final after = paras.indexWhere(outside, index);
    return (first, (after < 0 ? paras.length : after) - 1);
  }

  void setCallout(int from, int to, BridgeCallout? callout) => change(() {
    final edits = [
      for (var index = from; index <= to; index++)
        if (paras[index].callout != callout)
          edit(.callout, at: marker(index), callout: callout),
    ];
    if (edits.isEmpty) return;
    write(edits);
    for (final para in paras.getRange(from, to + 1)) {
      para.callout = callout;
    }
    _reshaped();
  });

  int? _preview;
  int? get preview => _preview;
  set preview(int? line) {
    if (line == _preview) return;
    _preview = line;
    _outline = null;
  }

  ParagraphOutline get _layout =>
      _outline ??= outline(paras, preview: _preview);

  List<bool> get begins => _layout.begins;
  List<bool> get ends => _layout.ends;
  List<bool> get hidden => _layout.hidden;
  List<int> get numbers => _layout.numbers;

  static ParagraphOutline outline(List<Para> paras, {int? preview}) {
    final opened = <int>{};
    if (preview != null && preview < paras.length) {
      var level = paras[preview].indent;
      for (var i = preview - 1; i >= 0 && level > 0; i--) {
        if (paras[i].indent < level) {
          level = paras[i].indent;
          opened.add(i);
        }
      }
    }
    final hidden = <bool>[];
    final numbers = <int>[];
    final counts = List.filled(maxIndent + 1, 0);
    final begins = List.filled(paras.length, false);
    final ends = List.filled(paras.length, false);
    int? above;
    int? fold;
    for (final (index, Para(:style, :indent, :callout)) in paras.indexed) {
      if (fold != null && indent <= fold) fold = null;
      hidden.add(fold != null);
      if (fold == null) {
        if (above == null || paras[above].callout?.id != callout?.id) {
          begins[index] = callout != null;
          counts.fillRange(0, counts.length, 0);
          if (above != null) ends[above] = paras[above].callout != null;
        }
        above = index;
      }
      if (fold == null && style == .folded && !opened.contains(index)) {
        fold = indent;
      }
      counts
        ..fillRange(indent + 1, counts.length, 0)
        ..[indent] = style == .numbered ? counts[indent] + 1 : 0;
      numbers.add(counts[indent]);
    }
    if (above != null) ends[above] = paras[above].callout != null;
    return (hidden: hidden, numbers: numbers, begins: begins, ends: ends);
  }

  Iterable<(int, int, int)> _parts(Pos a, Pos b) sync* {
    if (compare(a, b) > 0) (a, b) = (b, a);
    for (var i = a.para; i <= b.para; i++) {
      final from = i == a.para ? a.offset : 0;
      final to = i == b.para ? b.offset : paras[i].text.length;
      if (from < to) yield (i, from, to);
    }
  }

  bool covered(Pos a, Pos b, BridgeMarkKind kind) => _parts(a, b).every(
    (part) => paras[part.$1]
        .runs(part.$2, part.$3)
        .every((run) => run.marks.containsKey(kind)),
  );

  void mark(Pos a, Pos b, BridgeMark mark, {required bool on}) =>
      _mark(a, b, on ? .mark : .unmark, {mark.kind}, [mark]);

  void clear(Pos a, Pos b) => _mark(a, b, .clear, {
    for (final kind in BridgeMarkKind.values)
      if (kind != BridgeMarkKind.value && kind != BridgeMarkKind.mention) kind,
  });

  void _mark(
    Pos a,
    Pos b,
    BridgeSectionEditKind how,
    Set<BridgeMarkKind> kinds, [
    List<BridgeMark> marks = const [],
  ]) => change(() {
    final edits = <BridgeSectionEdit>[];
    for (final (index, from, to) in _parts(a, b)) {
      final para = paras[index];
      for (final kind in kinds) {
        para.unmark(kind, from, to);
      }
      if (how == .mark) {
        para.marks.add((mark: marks.single, start: from, end: to));
      }
      final start = flat((para: index, offset: from));
      edits.add(edit(how, at: start, end: start + to - from, marks: marks));
    }
    if (edits.isEmpty) return;
    write(edits);
    _reshaped();
  });
}
