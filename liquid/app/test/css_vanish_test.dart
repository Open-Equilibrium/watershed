import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';
import 'css_restyle.dart';

final _restyles = <String, Restyle>{
  'box that floats above the page table': (
    view: '<table className="page">$floated</table>',
    from: 'position: static',
    to: 'position: absolute',
  ),
  'box that floats above an inline table': (
    view: pageOf('<div><table className="inline">$floated</table></div>'),
    from: 'position: static',
    to: 'position: absolute',
  ),
  'inline table that hides': hides(
    '<div><table className="move">$table</table></div>',
    'inline-table',
  ),
  'positioned words in a box that hides': hides(
    '<div className="move"><p className="held">words</p><p className="loose">word</p></div>',
    'block',
  ),
  'span that hides alone': hides(
    '<div><span className="move">words</span></div>',
    'inline',
  ),
  'span that hides among words': hides(
    '<div>one<span className="move edged">two<b>three</b></span>four</div>',
    'inline',
  ),
  'span that hides with a block in it': hides(
    '<div>one<span className="move">two<p>three</p><button className="bar">x</button></span></div>',
    'inline',
  ),
  'inline block that hides among words': hides(
    '<div>one<span className="move edged raised">two</span>four</div>',
    'inline-block',
  ),
  'inline block that hides among wrapping words': hides(
    '<div className="thin">one two <span className="move edged">three</span>four five six</div>',
    'inline-block',
  ),
  'span that hides in a justified line from the right': hides(
    '<div className="thin back">one <span className="move edged">two</span>three four five</div>',
    'inline',
  ),
  'image that hides alone': hides(
    '<div><svg className="move ink" width="20" height="30" viewBox="0 0 2 3" /></div>',
    'inline',
  ),
  'first of two legends that hides': hides(
    '<fieldset className="framed"><legend className="move">$bar</legend><legend>$nextBar</legend>$bar</fieldset>',
    'block',
  ),
  'first of two legends that floats': floats(
    '<fieldset className="framed"><legend className="move">$bar</legend><legend>$nextBar</legend>$bar</fieldset>',
  ),
  'box that floats above plain boxes': floats(
    '<div className="held">$nextBar<i className="bar odd move" />$bar</div>',
  ),
  'words that hide': hides('<div className="move">words word</div>', 'block'),
  'inline block between spaces': hides(
    '<div>one <span className="move">two</span> three</div>',
    'inline-block',
  ),
  'inline block before a space': hides(
    '<div><span className="move">two</span> three</div>',
    'inline-block',
  ),
  'inline block after a space': hides(
    '<div className="end">one <span className="move">two</span></div>',
    'inline-block',
  ),
  'span that ends in a space': hides(
    '<div>one <span className="move">two </span>three</div>',
    'inline',
  ),
  'span that ends in a space before a space': hides(
    '<div>one<span className="move">two </span> three</div>',
    'inline',
  ),
  'span between spaces': hides(
    '<div>one <span className="move">two</span> three</div>',
    'inline',
  ),
  'span before a space': hides(
    '<div><span className="move">two</span> three</div>',
    'inline',
  ),
  'space between two hidden boxes': hides(
    '<div>one <span className="move">a</span> <span className="move">b</span> two</div>',
    'inline-block',
  ),
  'inline block after a space in a shrunk box': hides(
    '<div className="shrunk">one <span className="move">two</span></div>',
    'inline-block',
  ),
  'inline block between spaces that wrap': hides(
    '<div className="thin">one two <span className="move">a</span> three</div>',
    'inline-block',
  ),
  'inline block between kept spaces': hides(
    '<div className="kept">one <span className="move">two</span> three</div>',
    'inline-block',
  ),
  'span around nested controls': hides(
    '<div>one<span className="move"><i className="in edged"><i className="in edged"><button>x</button><input /></i></i></span>two</div>',
    'inline',
  ),
  'cell that hides in a flex box': hides(
    '<div className="flexed"><div className="move">two</div>$bar</div>',
    'table-cell',
  ),
  'element without a box that hides around a faded block': hides(
    '<div><div className="move"><p className="dim bar" /></div>$bar</div>',
    'contents',
  ),
  'first column that hides in a coloured group': hides(
    '<table className="roomy"><colgroup className="blend"><col className="move" /><col /></colgroup>$table</table>',
    'table-column',
  ),
  'row that hides under a cell as wide as a table may be': hides(
    '<table><tbody><tr><td rowSpan={2} colSpan={1000}>x</td></tr><tr className="move" /><tr><td>word</td></tr></tbody></table>',
    'table-row',
  ),
  'span around an inline block': hides(
    '<div>one<span className="move"><i className="bar in" /></span>two</div>',
    'inline',
  ),
};

const _hiding =
    ' .shrunk { float: left; background: lime; } .kept { white-space: pre-wrap; }'
    ' .flexed { display: flex; } .roomy td { padding: 4px; } .blend { background: linear-gradient(90deg, red, blue); }'
    ' .dim { animation: dim 9s infinite; } @keyframes dim { from, to { opacity: 0.6; } }'
    ' .end { text-align: right; } .in { display: inline-block; }'
    ' @keyframes gone { 0%, 30% { display: block; } 31%, 70% { display: none; } 71%, 100% { display: block; } }'
    ' .gone { animation: gone 1s linear infinite; }';

const _random =
    ' .page { width: 300px; } .c0 { background: #fcc; } .c1 { background: #cfc; } .c2 { background: #ccf; }'
    ' .cols { column-count: 3; column-gap: 6px; } .gaps { border-spacing: 5px 3px; } .joint { border-collapse: collapse; }'
    ' .joint td { border: 2px solid red; } .brk { break-after: column; } .avoid { break-inside: avoid; }'
    ' .open { display: contents; } .tall { height: 35px; } .flex { display: flex; gap: 4px; }';

final class _Page(int seed, final int hidden) {
  final _chance = Random(seed);
  var boxes = 0;
  late String display;

  String _pick(List<String> looks) => looks[_chance.nextInt(looks.length)];

  bool _once(int often) => _chance.nextInt(often) == 0;

  String _box(
    String tag,
    String shown,
    String inside, {
    String look = '',
    String more = '',
  }) {
    final hides = boxes++ == hidden;
    if (hides) display = shown;
    return '<$tag className="$look c${_chance.nextInt(4)}${hides ? ' move' : ''}"$more>$inside</$tag>';
  }

  String _some(int most, String Function() one) =>
      [for (var n = _chance.nextInt(most); n >= 0; n--) one()].join();

  String _words() => _some(9, () => 'word ');

  String _cell(int depth) => _box(
    'td',
    'table-cell',
    _once(5) ? _block(depth) : 'ab',
    more: ' colSpan={${_once(6) ? 2 : 1}} rowSpan={${_once(6) ? 2 : 1}}',
  );

  String _row(int depth) =>
      _box('tr', 'table-row', _some(4, () => _cell(depth)));

  String _col(int width) =>
      _box('col', 'table-column', '', more: ' style={{ width: $width }}');

  String _table(int depth) => _box(
    'table',
    'table',
    [
      if (_once(4)) _box('caption', 'table-caption', 'cap'),
      if (_once(3)) '<colgroup>${_col(50)}${_col(20)}</colgroup>',
      if (_once(3)) _box('thead', 'table-header-group', _row(depth)),
      _box('tbody', 'table-row-group', _some(4, () => _row(depth))),
    ].join(),
    look: _pick(['', 'gaps', 'joint']),
  );

  String _block(int depth) {
    if (depth == 0) return _box('p', 'block', _words());
    String some([int most = 3]) => _some(most, () => _block(depth - 1));
    return switch (_chance.nextInt(9)) {
      0 || 1 => _box('div', 'block', some(5), look: 'cols'),
      2 || 3 => _table(depth - 1),
      4 => _box('div', 'flex', some(), look: 'flex'),
      5 => _box('div', 'contents', '${_words()}${some()}', look: 'open'),
      6 => _box(
        'p',
        'block',
        [
          _words(),
          _box('span', 'inline', _words(), look: 'edged'),
          _words(),
          _box('i', 'inline-block', '', look: 'bar'),
          _words(),
        ].join(),
      ),
      _ => _box(
        'div',
        'block',
        some(),
        look: _pick(['', 'tall', 'brk', 'avoid']),
      ),
    };
  }

  late final view =
      '<div className="${_once(3) ? 'cols' : ''}">${_block(2)}${_block(1)}</div>';
}

Restyle _randomly(int seed) {
  final boxes = (_Page(seed, -1)..view).boxes;
  final page = _Page(seed, Random(seed).nextInt(boxes));
  return hides(page.view, page.display);
}

void main() {
  final apps = LiveApps()..start();
  for (final MapEntry(key: name, value: item) in _restyles.entries) {
    testWidgets('a $name looks as if it never moved', (tester) async {
      await looksUnmoved(apps, tester, item, more: _hiding);
    });
  }

  for (var seed = 0; seed < 12; seed++) {
    testWidgets('a random box that hides looks as if it never moved: $seed', (
      tester,
    ) async {
      await looksUnmoved(apps, tester, _randomly(seed), more: _random);
    });
  }

  testWidgets('a box that floats goes on when its App draws anew', (
    tester,
  ) async {
    final item = floats(
      '<div className="held">words<i className="bar odd move" />word</div>',
    );
    final alone = await moving(apps, tester, item);
    final drawn = await moving(apps, tester, item, redrawn: true);
    for (final (at, pixels) in alone.indexed) {
      expect(listEquals(drawn[at], pixels), isTrue, reason: '${times[at]}');
    }
  });

  testWidgets('a box in a row that hides keeps its scroll place', (
    tester,
  ) async {
    final item = hides(
      '<table><tbody><tr className="move"><td><div className="port"><p className="deep" /></div></td></tr></tbody></table>',
      'table-row',
    );
    final app = await apps.open(
      tester,
      item.view,
      css:
          '.port { width: 60px; height: 30px; overflow: auto; } .deep { height: 200px; }'
          ' .move { animation: gone 1s linear infinite; }'
          ' @keyframes gone { 0%, 30% { display: table-row; } 31%, 70% { display: none; } 71%, 100% { display: table-row; } }',
    );
    app.page.input.scrolls.to(app.box('port'), null, 80, smooth: false);
    final scene = sceneOf(tester);
    final start = scene.now;
    for (final time in times) {
      scene.step(start + time);
      await tester.pump();
    }
    expect(app.box('port').scroll.dy, 80);
  });

  testWidgets('an inline block in a hidden span has no size', (tester) async {
    final app = await apps.open(
      tester,
      pageOf(
        '<div>one<span className="spin"><i className="bar in" /></span>two</div>',
      ),
      css:
          '$restyleCss $_hiding .spin { animation: spin 1s linear infinite; }'
          ' @keyframes spin { 0%, 30% { display: inline; } 31%, 70% { display: none; } 71%, 100% { display: inline; } }',
    );
    final scene = sceneOf(tester);
    final start = scene.now;
    final sizes = <Size>[];
    for (final time in times) {
      scene.step(start + time);
      await tester.pump();
      sizes.add(app.rect(app.box('in')).size);
    }
    const shown = Size(30, 10);
    expect(sizes, [shown, Size.zero, shown, shown, Size.zero, shown]);
  });

  for (final selector in const ['.page', ':root']) {
    testWidgets('a hidden $selector draws nothing and takes no hit', (
      tester,
    ) async {
      final app = await apps.open(
        tester,
        '<main className="page"><p>words</p>$bar</main>',
        css:
            '$restyleCss $_hiding $selector { animation: gone 1s linear infinite; }',
      );
      final scene = sceneOf(tester);
      final start = scene.now;
      final marks = <bool>[];
      final hits = <bool>[];
      for (final time in times) {
        scene.step(start + time);
        await tester.pump();
        marks.add((await pixelsOf(tester)).toSet().length > 1);
        hits.add(
          scene.hit(const Offset(5, 5))?.within(app.box('page')) ?? false,
        );
      }
      expect(marks, [true, false, true, true, false, true]);
      expect(hits, [true, false, true, true, false, true]);
    });
  }
}
