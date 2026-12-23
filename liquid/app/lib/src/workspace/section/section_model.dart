import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import '../../editing/lines.dart';
import '../../editing/text_change.dart';
import '../../rust/api/section.dart';
import '../../rust/api/workspace.dart';

typedef Pos = ({int para, int offset});
typedef Selection = ({Pos base, Pos extent});
typedef Marks = Map<BridgeMarkKind, BridgeMark>;
typedef Span = ({BridgeMark mark, int start, int end});
typedef Run = ({int start, int end, Marks marks});
typedef ValueRun = ({int para, int start, int end, String formula});
typedef LinkRun = ({int para, int start, int end, String url});
typedef _Held = ({int at, String gone, int came, Marks marks});

const softBreak = '\u2028';

const growing = {
  BridgeMarkKind.bold,
  BridgeMarkKind.italic,
  BridgeMarkKind.strike,
};

int compare(Pos a, Pos b) =>
    a.para != b.para ? a.para - b.para : a.offset - b.offset;

BridgeTextStyle continued(BridgeTextStyle style) => switch (style) {
  BridgeTextStyle.bullet || BridgeTextStyle.numbered => style,
  BridgeTextStyle.todo || BridgeTextStyle.done => BridgeTextStyle.todo,
  _ => BridgeTextStyle.paragraph,
};

const maxIndent = 6;

bool listed(BridgeTextStyle style) =>
    style == BridgeTextStyle.bullet ||
    style == BridgeTextStyle.numbered ||
    style == BridgeTextStyle.todo ||
    style == BridgeTextStyle.done;

class Para {
  Para([this.style = BridgeTextStyle.paragraph, this.indent = 0]);

  Para.of(BridgeParagraph paragraph)
    : id = paragraph.id,
      style = paragraph.style,
      indent = paragraph.indent {
    for (final run in paragraph.runs) {
      write(run.text, run.marks);
    }
  }

  String id = '';
  BridgeTextStyle style;
  int indent;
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

  BridgeParagraph slice(int from, int to) => BridgeParagraph(
    id: id,
    style: style,
    indent: indent,
    runs: [
      for (final (:start, :end, :marks) in runs(from, to))
        BridgeRun(text: text.substring(start, end), marks: [...marks.values]),
    ],
  );

  bool same(Para other) {
    if (other.text != text || other.style != style || other.indent != indent) {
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

  Para tail(int from) => Para(style, indent)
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
  BridgeTextStyle style = BridgeTextStyle.paragraph,
  Iterable<BridgeMark> marks = const [],
  int level = 0,
}) => BridgeSectionEdit(
  kind: kind,
  at: at,
  end: end ?? at,
  text: text,
  style: style,
  marks: [...marks],
  level: level,
);

class SectionModel extends ChangeNotifier {
  SectionModel(List<BridgeParagraph> paragraphs, {required this.send}) {
    load(paragraphs);
  }

  final void Function(List<BridgeSectionEdit> edits) send;
  final field = TextEditingController.fromValue(
    const TextEditingValue(selection: TextSelection.collapsed(offset: 0)),
  );
  List<Para> paras = [];
  _Held? _held;
  var _depth = 0;
  var _typing = false;
  var _quiet = false;
  var _writing = false;
  var _restyled = false;
  String? _seen;
  ({List<bool> hidden, List<int> numbers})? _outline;

  bool get writing => _writing;
  bool get holding => _held != null;

  void _tell(BridgeSectionEdit edit) {
    if (!_quiet) send([edit]);
  }

  T change<T>(T Function() edits) {
    _depth++;
    try {
      return edits();
    } finally {
      if (--_depth == 0) {
        if (!_typing) show();
        _seen = field.text;
        if (_restyled) {
          _restyled = false;
          _outline = null;
          notifyListeners();
        }
      }
    }
  }

  static String _shown(Iterable<Para> paras) =>
      paras.map((para) => para.text.replaceAll('\n', softBreak)).join('\n');

  void show() {
    final text = _shown(paras);
    if (text != field.text) _put(joined(field.text, field.value, text));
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
    if (next.length == paras.length &&
        next.indexed.every((item) => item.$2.same(paras[item.$1]))) {
      for (final (index, para) in next.indexed) {
        paras[index].id = para.id;
      }
      return;
    }
    final held = _held;
    if (held == null) return change(() => _take(next));
    final (:at, :gone, :came, :marks) = held;
    final from = field.text.replaceRange(at, at + came, gone);
    final theirs = _shown(next);
    final value = joined(from, field.value, theirs);
    final mine = changeBetween(
      theirs,
      value.text,
      value.selection.extentOffset,
    );
    _held = null;
    change(() {
      _take(next);
      _put(value);
      typed(mine, marks, composing: true);
    });
  }

  void _take(List<Para> next) {
    paras = next;
    _restyled = true;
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
    final text = _seen!.substring(at, at + came).replaceAll(softBreak, '\n');
    send([
      if (gone.isNotEmpty)
        edit(
          BridgeSectionEditKind.splice,
          at: at + 1,
          end: at + 1 + gone.length,
        ),
      if (text.isNotEmpty)
        edit(
          BridgeSectionEditKind.insert,
          at: at + 1,
          text: text,
          marks: marks.values,
        ),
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
    for (final (:mark, :start, :end) in paras[para].spansOf(
      BridgeMarkKind.link,
    ))
      (para: para, start: start, end: end, url: mark.url!),
  ];

  LinkRun? linkAt(Pos at) =>
      linksOf(at.para)
          .where((link) => link.start <= at.offset && at.offset < link.end)
          .firstOrNull;

  Pos insert(Pos at, String text, Marks wanted) => change(() {
    if (text.isEmpty) return at;
    text = text.replaceAll(softBreak, '\n');
    final para = paras[at.para];
    final rest = para.tail(at.offset);
    para
      ..cut(at.offset)
      ..write(text, wanted.values)
      ..join(rest);
    _tell(
      edit(
        BridgeSectionEditKind.insert,
        at: flat(at),
        text: text,
        marks: wanted.values,
      ),
    );
    return (para: at.para, offset: at.offset + text.length);
  });

  Pos delete(Pos a, Pos b) => change(() {
    if (compare(a, b) > 0) (a, b) = (b, a);
    if (compare(a, b) == 0) return a;
    final gone = edit(BridgeSectionEditKind.splice, at: flat(a), end: flat(b));
    final tail = paras[b.para].tail(b.offset);
    paras[a.para]
      ..cut(a.offset)
      ..join(tail);
    if (b.para > a.para) {
      paras.removeRange(a.para + 1, b.para + 1);
      _restyled = true;
    }
    _tell(gone);
    return a;
  });

  Pos split(Pos at, {BridgeTextStyle? style}) => change(() {
    final para = paras[at.para];
    final next = at.offset == 0
        ? BridgeTextStyle.paragraph
        : style ?? continued(para.style);
    final made = edit(BridgeSectionEditKind.split, at: flat(at), style: next);
    if (at.offset == 0) {
      paras.insert(at.para, Para(next, para.indent));
    } else {
      paras.insert(at.para + 1, para.tail(at.offset)..style = next);
      para.cut(at.offset);
    }
    _restyled = true;
    _tell(made);
    return (para: at.para + 1, offset: 0);
  });

  Pos tail() => change(() {
    final last = paras.length - 1;
    if (hidden[last]) {
      final made = edit(BridgeSectionEditKind.append, at: length);
      paras.add(Para());
      _restyled = true;
      _tell(made);
      return (para: last + 1, offset: 0);
    }
    final at = end(last);
    return at.offset == 0 ? at : split(at, style: BridgeTextStyle.paragraph);
  });

  void cut(int para) => change(() {
    if (para > 0) {
      paras.removeRange(para, paras.length);
    } else if (paras.length > 1) {
      paras.removeAt(0);
    } else {
      paras = [Para()];
    }
    _restyled = true;
  });

  void indentTo(int index, int level) => change(() {
    final para = paras[index];
    if (para.indent == level) return;
    para.indent = level;
    _tell(edit(BridgeSectionEditKind.indent, at: marker(index), level: level));
    _restyled = true;
  });

  void restyle(int index, BridgeTextStyle style) => change(() {
    final para = paras[index];
    if (para.style == style) return;
    para.style = style;
    _tell(edit(BridgeSectionEditKind.style, at: marker(index), style: style));
    _restyled = true;
  });

  List<bool> get hidden => (_outline ??= _outlined()).hidden;
  List<int> get numbers => (_outline ??= _outlined()).numbers;

  ({List<bool> hidden, List<int> numbers}) _outlined() {
    final hidden = <bool>[];
    final numbers = <int>[];
    final counts = List.filled(maxIndent + 1, 0);
    int? fold;
    for (final Para(:style, :indent) in paras) {
      if (fold != null && indent <= fold) fold = null;
      hidden.add(fold != null);
      if (fold == null && style == BridgeTextStyle.folded) fold = indent;
      counts
        ..fillRange(indent + 1, counts.length, 0)
        ..[indent] = style == BridgeTextStyle.numbered ? counts[indent] + 1 : 0;
      numbers.add(counts[indent]);
    }
    return (hidden: hidden, numbers: numbers);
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

  void mark(Pos a, Pos b, BridgeMark mark, {required bool on}) => _mark(
    a,
    b,
    on ? BridgeSectionEditKind.mark : BridgeSectionEditKind.unmark,
    {mark.kind},
    [mark],
  );

  void clear(Pos a, Pos b) => _mark(a, b, BridgeSectionEditKind.clear, {
    for (final kind in BridgeMarkKind.values)
      if (kind != BridgeMarkKind.value) kind,
  });

  void _mark(
    Pos a,
    Pos b,
    BridgeSectionEditKind how,
    Set<BridgeMarkKind> kinds, [
    List<BridgeMark> marks = const [],
  ]) {
    final edits = <BridgeSectionEdit>[];
    for (final (index, from, to) in _parts(a, b)) {
      final para = paras[index];
      for (final kind in kinds) {
        para.unmark(kind, from, to);
      }
      if (how == BridgeSectionEditKind.mark) {
        para.marks.add((mark: marks.single, start: from, end: to));
      }
      final start = flat((para: index, offset: from));
      edits.add(edit(how, at: start, end: start + to - from, marks: marks));
    }
    if (edits.isEmpty) return;
    send(edits);
    notifyListeners();
  }
}
