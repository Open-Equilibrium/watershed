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
  'span around an inline block': hides(
    '<div>one<span className="move"><i className="bar in" /></span>two</div>',
    'inline',
  ),
};

const _hiding =
    ' .shrunk { float: left; background: lime; } .kept { white-space: pre-wrap; }'
    ' .end { text-align: right; } .in { display: inline-block; }'
    ' @keyframes gone { 0%, 30% { display: block; } 31%, 70% { display: none; } 71%, 100% { display: block; } }'
    ' .gone { animation: gone 1s linear infinite; }';

void main() {
  final apps = LiveApps()..start();
  for (final MapEntry(key: name, value: item) in _restyles.entries) {
    testWidgets('a $name looks as if it never moved', (tester) async {
      await looksUnmoved(apps, tester, item, more: _hiding);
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
