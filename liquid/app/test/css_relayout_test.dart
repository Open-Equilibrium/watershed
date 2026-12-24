import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_lines.dart';

import 'css_conformance/live.dart';

const _changes = {
  '.text': [
    'text-indent: 20px',
    'tab-size: 1',
    'hyphens: auto',
    'text-wrap: nowrap',
    'text-wrap: balance',
    'direction: rtl',
    'word-break: break-all',
    'word-spacing: 5px',
    'letter-spacing: 2px',
    'line-height: 30px',
    'white-space: pre',
    'columns: 2',
    'column-count: 2',
    'column-width: 60px',
  ],
  '.first': ['order: 2', 'float: right', 'align-self: end', 'flex: 1'],
  '.list': [
    'list-style-position: inside',
    'padding-left: 60px',
    'list-style-type: "long marker"',
  ],
  '.table': [
    'border-collapse: collapse',
    'border-spacing: 9px',
    'caption-side: bottom',
    'table-layout: fixed',
  ],
  '.field': ['field-sizing: content', 'appearance: none', 'font-size: 30px'],
  '.menu': ['field-sizing: content', 'appearance: none'],
};

const _view = '''
<main className="page" lang="en">
  <p className="text">Internationalisation of\t{"\\t"}representations goes on and on and on</p>
  <div className="row"><b className="first">one</b><b className="second">two and more</b></div>
  <ul className="list"><li><span className="item">item</span></li></ul>
  <table className="table"><caption className="caption">Words</caption><tbody><tr><td className="cell">a</td><td className="other">longer</td></tr></tbody></table>
  <textarea className="field" defaultValue="words" />
  <select className="menu"><option>a</option><option>much longer</option></select>
</main>
''';

const _css =
    '.page { width: 300px; } .row { display: flex; height: 40px; } .text { overflow-wrap: break-word; }'
    ' .list { list-style-position: outside; } .table { width: 200px; } td { border: 2px solid red; }';

void main() {
  final apps = LiveApps()..start();
  for (final MapEntry(key: part, value: declarations) in _changes.entries) {
    testWidgets('what hovering changes in $part is laid out again', (
      tester,
    ) async {
      List<Object?> seen(LiveApp app) => [
        for (final box in app.box('page').all) ...[
          app.rect(box),
          for (final part in box.lines?.parts ?? const <Part>[]) part.rect,
        ],
      ];
      final stale = <String>[];
      for (final declaration in declarations) {
        final still = await apps.open(
          tester,
          _view,
          css: '$_css $part { $declaration; }',
        );
        final wanted = '${seen(still)}';
        final moved = await apps.open(
          tester,
          _view,
          css: '$_css .page:hover $part { $declaration; }',
        );
        final mouse = await tester.createGesture(kind: .mouse);
        await mouse.addPointer(location: const Offset(590, 590));
        await mouse.moveTo(moved.rect(moved.box('item')).center);
        await moved.rest();
        if ('${seen(moved)}' != wanted) stale.add(declaration);
        await mouse.removePointer();
        await moved.rest();
      }
      expect(stale, isEmpty);
    });
  }

  testWidgets('a field sized by its content grows with what is typed', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main className="page"><input className="line" placeholder="ab" />'
      '<textarea className="area" /></main>',
      css: 'input, textarea { field-sizing: content; font-size: 20px; }',
    );
    Size size(String name) => app.rect(app.box(name)).size;
    for (final (at, name) in ['line', 'area'].indexed) {
      final before = size(name);
      final field = find.byType(TextField).at(at);
      await tester.enterText(field, 'abcdefgh');
      await app.rest();
      final grown = size(name);
      expect(grown.width, greaterThan(before.width + 60), reason: name);
      await tester.enterText(field, 'abcdefg');
      await app.rest();
      expect(size(name).width, lessThan(grown.width), reason: name);
    }
    final tall = size('area').height;
    await tester.enterText(find.byType(TextField).last, 'a\nb');
    await app.rest();
    expect(size('area').height, greaterThan(tall));
  });

  testWidgets('an inline element broken by a block shrinks with its lines', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main className="page"><div className="row"><textarea className="area" />'
      '<div className="rest"><span className="part">one two three four five six'
      '<i className="block">x</i>seven<i className="block">y</i></span></div></div></main>',
      css:
          '.row { display: flex; } .rest { flex: 1; min-width: 0; }'
          ' .block { display: block; } .area { flex: none; width: 200px; }',
    );
    final wide = app.rect(app.box('part')).width;
    final corner = await tester.startGesture(
      app.rect(app.box('area')).bottomRight - const Offset(4, 4),
      kind: .mouse,
    );
    await corner.moveBy(const Offset(250, 0));
    await tester.pump();
    final row = app.rect(app.box('rest')).width;
    expect(row, lessThan(wide));
    expect(app.rect(app.box('part')).width, lessThanOrEqualTo(row));
    await corner.up();
  });
}
