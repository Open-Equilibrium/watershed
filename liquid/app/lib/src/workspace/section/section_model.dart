import 'package:flutter/foundation.dart';

import '../../rust/api/section.dart';
import '../../rust/api/workspace.dart';

typedef Pos = ({int para, int offset});
typedef Span = ({BridgeMark mark, int start, int end});
typedef ValueRun = ({int para, int start, int end, String formula});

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
  Para(this.id, this.style, this.text, this.marks);

  String id;
  BridgeTextStyle style;
  String text;
  List<Span> marks;
  int indent = 0;
  double? height;
  final version = ValueNotifier(0);

  void changed() => version.value++;

  Map<BridgeMarkKind, BridgeMark> marksAt(int offset) => {
    for (final span in marks)
      if (span.start <= offset && offset < span.end) span.mark.kind: span.mark,
  };

  BridgeParagraph slice(int from, int to) {
    final runs = <BridgeRun>[];
    var at = from;
    while (at < to) {
      final marks = marksAt(at);
      var end = at + 1;
      while (end < to && mapEquals(marksAt(end), marks)) {
        end++;
      }
      runs.add(
        BridgeRun(text: text.substring(at, end), marks: marks.values.toList()),
      );
      at = end;
    }
    return BridgeParagraph(id: id, style: style, indent: indent, runs: runs);
  }

  void cut(BridgeMarkKind kind, int from, int to) {
    marks = [
      for (final span in marks)
        if (span.mark.kind != kind || span.end <= from || span.start >= to)
          span
        else ...[
          if (span.start < from)
            (mark: span.mark, start: span.start, end: from),
          if (span.end > to) (mark: span.mark, start: to, end: span.end),
        ],
    ];
  }
}

BridgeSectionEdit edit(
  BridgeSectionEditKind kind, {
  required int at,
  int? end,
  String text = '',
  BridgeTextStyle style = BridgeTextStyle.paragraph,
  List<BridgeMark> marks = const [],
  int level = 0,
}) => BridgeSectionEdit(
  kind: kind,
  at: at,
  end: end ?? at,
  text: text,
  style: style,
  marks: marks,
  level: level,
);

class SectionModel extends ChangeNotifier {
  SectionModel(List<BridgeParagraph> paragraphs, {required this.send}) {
    load(paragraphs);
  }

  final void Function(List<BridgeSectionEdit> edits) send;
  List<Para> paras = [];

  ValueRun? valueAt(Pos at) {
    final para = paras[at.para];
    if (at.offset < 0 || at.offset >= para.text.length) return null;
    final formula = para.marksAt(at.offset)[BridgeMarkKind.value]?.formula;
    if (formula == null) return null;
    return (
      para: at.para,
      start: at.offset,
      end: at.offset + 1,
      formula: formula,
    );
  }

  void load(List<BridgeParagraph> paragraphs) {
    paras = [
      for (final paragraph in paragraphs) _para(paragraph),
      if (paragraphs.isEmpty) Para('', BridgeTextStyle.paragraph, '', []),
    ];
    notifyListeners();
  }

  static Para _para(BridgeParagraph paragraph) {
    final marks = <Span>[];
    final text = StringBuffer();
    for (final run in paragraph.runs) {
      final start = text.length;
      text.write(run.text);
      for (final mark in run.marks) {
        final last = marks.lastIndexWhere((span) => span.mark == mark);
        if (last >= 0 && marks[last].end == start) {
          marks[last] = (
            mark: mark,
            start: marks[last].start,
            end: text.length,
          );
        } else {
          marks.add((mark: mark, start: start, end: text.length));
        }
      }
    }
    return Para(paragraph.id, paragraph.style, text.toString(), marks)
      ..indent = paragraph.indent;
  }

  void adopt(List<BridgeParagraph> paragraphs) {
    if (!same(paragraphs)) return load(paragraphs);
    for (final (index, paragraph) in paragraphs.indexed) {
      paras[index].id = paragraph.id;
    }
  }

  bool same(List<BridgeParagraph> paragraphs) {
    if (paragraphs.length != paras.length) return false;
    for (var i = 0; i < paras.length; i++) {
      final other = _para(paragraphs[i]);
      final mine = paras[i];
      if (other.text != mine.text ||
          other.style != mine.style ||
          other.indent != mine.indent) {
        return false;
      }
      final edges = {
        for (final span in [...other.marks, ...mine.marks]) ...[
          span.start,
          span.end,
        ],
      };
      for (final o in edges) {
        if (!mapEquals(other.marksAt(o), mine.marksAt(o))) return false;
      }
    }
    return true;
  }

  int get length =>
      flat((para: paras.length - 1, offset: paras.last.text.length));

  int flat(Pos at) {
    var units = 0;
    for (var i = 0; i < at.para; i++) {
      units += 1 + paras[i].text.length;
    }
    return units + 1 + at.offset;
  }

  int marker(int para) => flat((para: para, offset: 0)) - 1;

  Pos at(int offset) {
    var left = offset;
    for (var i = 0; i < paras.length; i++) {
      if (left <= paras[i].text.length) return (para: i, offset: left);
      left -= paras[i].text.length + 1;
    }
    return end(paras.length - 1);
  }

  Pos end(int para) => (para: para, offset: paras[para].text.length);

  void insert(Pos at, String text, Map<BridgeMarkKind, BridgeMark> wanted) {
    if (text.isEmpty) return;
    final para = paras[at.para];
    final offset = at.offset;
    final added = text.length;
    para.text = para.text.replaceRange(offset, offset, text);
    para.marks = [
      for (final span in para.marks)
        if (span.end <= offset)
          span
        else if (span.start >= offset)
          (mark: span.mark, start: span.start + added, end: span.end + added)
        else
          (mark: span.mark, start: span.start, end: span.end + added),
    ];
    for (final kind in BridgeMarkKind.values) {
      para.cut(kind, offset, offset + added);
    }
    for (final mark in wanted.values) {
      para.marks.add((mark: mark, start: offset, end: offset + added));
    }
    send([
      edit(
        BridgeSectionEditKind.insert,
        at: flat(at),
        text: text,
        marks: wanted.values.toList(),
      ),
    ]);
    para.changed();
  }

  Pos delete(Pos a, Pos b) {
    if (compare(a, b) > 0) (a, b) = (b, a);
    if (compare(a, b) == 0) return a;
    final from = flat(a);
    final to = flat(b);
    final first = paras[a.para];
    final last = paras[b.para];
    final tail = last.text.substring(b.offset);
    final shift = a.offset - b.offset;
    final tailMarks = [
      for (final span in last.marks)
        if (span.end > b.offset)
          (
            mark: span.mark,
            start: (span.start < b.offset ? b.offset : span.start) + shift,
            end: span.end + shift,
          ),
    ];
    first.marks = [
      for (final span in first.marks)
        if (span.start < a.offset)
          (
            mark: span.mark,
            start: span.start,
            end: span.end < a.offset ? span.end : a.offset,
          ),
      ...tailMarks,
    ];
    first.text = first.text.substring(0, a.offset) + tail;
    if (b.para > a.para) paras.removeRange(a.para + 1, b.para + 1);
    send([edit(BridgeSectionEditKind.splice, at: from, end: to)]);
    first.changed();
    if (b.para > a.para) notifyListeners();
    return a;
  }

  Pos split(Pos at, {BridgeTextStyle? style}) {
    final para = paras[at.para];
    if (at.offset == 0) {
      send([
        edit(
          BridgeSectionEditKind.split,
          at: flat(at),
          style: BridgeTextStyle.paragraph,
        ),
      ]);
      paras.insert(
        at.para,
        Para('', BridgeTextStyle.paragraph, '', [])..indent = para.indent,
      );
      notifyListeners();
      return (para: at.para + 1, offset: 0);
    }
    final next = style ?? continued(para.style);
    send([edit(BridgeSectionEditKind.split, at: flat(at), style: next)]);
    final tail = Para('', next, para.text.substring(at.offset), [
      for (final span in para.marks)
        if (span.end > at.offset)
          (
            mark: span.mark,
            start:
                (span.start < at.offset ? at.offset : span.start) - at.offset,
            end: span.end - at.offset,
          ),
    ])..indent = para.indent;
    para.text = para.text.substring(0, at.offset);
    para.marks = [
      for (final span in para.marks)
        if (span.start < at.offset)
          (
            mark: span.mark,
            start: span.start,
            end: span.end < at.offset ? span.end : at.offset,
          ),
    ];
    paras.insert(at.para + 1, tail);
    para.changed();
    notifyListeners();
    return (para: at.para + 1, offset: 0);
  }

  Pos tail() {
    final last = paras.length - 1;
    if (folded()[last]) {
      send([
        edit(
          BridgeSectionEditKind.append,
          at: length,
          style: BridgeTextStyle.paragraph,
        ),
      ]);
      paras.add(Para('', BridgeTextStyle.paragraph, '', []));
      notifyListeners();
      return (para: last + 1, offset: 0);
    }
    final at = end(last);
    return paras[last].text.isEmpty
        ? at
        : split(at, style: BridgeTextStyle.paragraph);
  }

  void cut(int para) {
    if (para > 0) {
      paras.removeRange(para, paras.length);
    } else if (paras.length > 1) {
      paras.removeAt(0);
    } else {
      paras = [Para('', BridgeTextStyle.paragraph, '', [])];
    }
    notifyListeners();
  }

  void indentTo(int index, int level) {
    final para = paras[index];
    if (para.indent == level) return;
    para.indent = level;
    send([edit(BridgeSectionEditKind.indent, at: marker(index), level: level)]);
    para.changed();
    notifyListeners();
  }

  List<bool> folded() {
    final hidden = List.filled(paras.length, false);
    int? fold;
    for (var index = 0; index < paras.length; index++) {
      final para = paras[index];
      if (fold != null && para.indent <= fold) fold = null;
      hidden[index] = fold != null;
      if (fold == null && para.style == BridgeTextStyle.folded) {
        fold = para.indent;
      }
    }
    return hidden;
  }

  void restyle(int index, BridgeTextStyle style) {
    final para = paras[index];
    if (para.style == style) return;
    para.style = style;
    send([edit(BridgeSectionEditKind.style, at: marker(index), style: style)]);
    para.changed();
    notifyListeners();
  }

  bool covered(Pos a, Pos b, BridgeMarkKind kind) {
    if (compare(a, b) > 0) (a, b) = (b, a);
    for (var i = a.para; i <= b.para; i++) {
      final para = paras[i];
      final from = i == a.para ? a.offset : 0;
      final to = i == b.para ? b.offset : para.text.length;
      for (var o = from; o < to; o++) {
        if (!para.marksAt(o).containsKey(kind)) return false;
      }
    }
    return true;
  }

  void mark(Pos a, Pos b, BridgeMark mark, {required bool on}) {
    if (compare(a, b) > 0) (a, b) = (b, a);
    final edits = <BridgeSectionEdit>[];
    for (var i = a.para; i <= b.para; i++) {
      final para = paras[i];
      final from = i == a.para ? a.offset : 0;
      final to = i == b.para ? b.offset : para.text.length;
      if (from >= to) continue;
      para.cut(mark.kind, from, to);
      if (on) para.marks.add((mark: mark, start: from, end: to));
      final start = flat((para: i, offset: from));
      edits.add(
        edit(
          on ? BridgeSectionEditKind.mark : BridgeSectionEditKind.unmark,
          at: start,
          end: start + to - from,
          marks: [mark],
        ),
      );
      para.changed();
    }
    if (edits.isNotEmpty) send(edits);
  }

  void clear(Pos a, Pos b) {
    if (compare(a, b) > 0) (a, b) = (b, a);
    final edits = <BridgeSectionEdit>[];
    for (var i = a.para; i <= b.para; i++) {
      final para = paras[i];
      final from = i == a.para ? a.offset : 0;
      final to = i == b.para ? b.offset : para.text.length;
      if (from >= to) continue;
      for (final kind in BridgeMarkKind.values) {
        para.cut(kind, from, to);
      }
      final start = flat((para: i, offset: from));
      edits.add(
        edit(BridgeSectionEditKind.clear, at: start, end: start + to - from),
      );
      para.changed();
    }
    if (edits.isNotEmpty) send(edits);
  }
}
