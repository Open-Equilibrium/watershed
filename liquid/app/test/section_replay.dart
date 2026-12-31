import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';

typedef _Cell = ({
  int unit,
  BridgeTextStyle style,
  int indent,
  BridgeCallout? callout,
  Map<BridgeMarkKind, BridgeMark> marks,
  String id,
});

const _start = -1;

class StoredSection(List<BridgeParagraph> paragraphs) {
  this {
    for (final BridgeParagraph(:style, :indent, :callout, :runs)
        in paragraphs) {
      _cells.add(_marker(style, indent, callout, _newId()));
      for (final BridgeRun(:text, :marks) in runs) {
        _cells.addAll(_units(text, marks));
      }
    }
  }

  final _cells = <_Cell>[];
  var _ids = 0;
  int writes = 0;

  String _newId() => 'p${_ids++}';

  static _Cell _marker(
    BridgeTextStyle style,
    int indent,
    BridgeCallout? callout,
    String id,
  ) => (
    unit: _start,
    style: style,
    indent: indent,
    callout: callout,
    marks: const {},
    id: id,
  );

  static Iterable<_Cell> _units(String text, List<BridgeMark> marks) => [
    for (final unit in text.codeUnits)
      (
        unit: unit,
        style: .paragraph,
        indent: 0,
        callout: null,
        marks: {for (final mark in marks) mark.kind: mark},
        id: '',
      ),
  ];

  int get length => _cells.length;

  void applyAll(Iterable<BridgeSectionEdit> edits) {
    writes++;
    edits.forEach(apply);
  }

  void apply(BridgeSectionEdit edit) {
    final BridgeSectionEdit(:kind, :at, :end, :text, :style, :marks, :level) =
        edit;
    RangeError.checkValueInInterval(at, 0, _cells.length);
    RangeError.checkValueInInterval(end, at, _cells.length);
    switch (kind) {
      case .splice || .insert:
        RangeError.checkNotNegative(at - 1);
        _cells.replaceRange(at, end, _units(text, marks));
      case .split:
        final above = _cells[at - 1].unit == _start;
        final line = _cells.lastIndexWhere(
          (cell) => cell.unit == _start,
          at - 1,
        );
        _cells.insert(
          above ? at - 1 : at,
          _marker(style, _cells[line].indent, _cells[line].callout, _newId()),
        );
      case .append:
        _cells.add(_marker(style, 0, null, _newId()));
      case .style:
        final (:indent, :callout, :id, unit: _, style: _, marks: _) = _line(at);
        _cells[at] = _marker(style, indent, callout, id);
      case .indent:
        final (:style, :callout, :id, unit: _, indent: _, marks: _) = _line(at);
        _cells[at] = _marker(style, level, callout, id);
      case .callout:
        final (:style, :indent, :id, unit: _, callout: _, marks: _) = _line(at);
        _cells[at] = _marker(style, indent, edit.callout, id);
      case .mark:
        _remark(at, end, (old) => {...old, marks.single.kind: marks.single});
      case .unmark:
        _remark(at, end, (old) => {...old}..remove(marks.single.kind));
      case .clear:
        _remark(at, end, (old) => {.value: ?old[BridgeMarkKind.value]});
      case .value:
        throw UnsupportedError('A value comes from the core.');
    }
  }

  _Cell _line(int at) => _cells[at].unit == _start
      ? _cells[at]
      : throw StateError('No Paragraph starts at $at.');

  void _remark(
    int from,
    int to,
    Map<BridgeMarkKind, BridgeMark> Function(Map<BridgeMarkKind, BridgeMark>)
    next,
  ) {
    for (var at = from; at < to; at++) {
      final (:unit, :style, :indent, :callout, :marks, :id) = _cells[at];
      if (unit == _start) throw StateError('A mark covers a Paragraph start.');
      _cells[at] = (
        unit: unit,
        style: style,
        indent: indent,
        callout: callout,
        marks: next(marks),
        id: id,
      );
    }
  }

  List<BridgeParagraph> get paragraphs {
    final shown = <BridgeParagraph>[];
    for (final (:unit, :style, :indent, :callout, :marks, :id) in _cells) {
      if (unit == _start) {
        shown.add(
          BridgeParagraph(
            id: id,
            style: style,
            indent: indent,
            callout: callout,
            runs: [],
          ),
        );
      } else {
        shown.last.runs.add(
          BridgeRun(text: .fromCharCode(unit), marks: [...marks.values]),
        );
      }
    }
    return shown;
  }
}

String written(Iterable<BridgeParagraph> paragraphs) => [
  for (final BridgeParagraph(:style, :indent, :callout, :runs) in paragraphs)
    '${style.name}/$indent ${callout?.id ?? ''} ${_marked(runs)}',
].join('\n');

String _marked(List<BridgeRun> runs) {
  final out = StringBuffer();
  var open = '';
  for (final BridgeRun(:text, :marks) in runs) {
    if (text.isEmpty) continue;
    final now = ([
      for (final BridgeMark(:kind, :url, :formula) in marks)
        '${kind.name}${url ?? formula ?? ''}',
    ]..sort()).join(',');
    if (now != open) out.write('{$now}');
    open = now;
    out.write(text.replaceAll('\n', '⏎'));
  }
  return '$out';
}
