import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';
import 'css_restyle.dart';

const _names = {
  '<label>Around <input className="it" /></label>': 'Around',
  '<label htmlFor="a">One</label><label htmlFor="a">Two</label><input id="a" className="it" />':
      'One Two',
  '<label>Every <input className="it" value="3" /> days</label>': 'Every days',
  '<label htmlFor="b">Every <input value="7" /> days in <select><option>May</option></select></label><input id="b" className="it" />':
      'Every 7 days in May',
  '<label>First <input /><input className="it" /></label>': '',
  '<label>Outer <div>Block</div>and <b>more</b><input className="it" /></label>':
      'Outer Block and more',
  '<label>Seen <b aria-hidden="true">*</b><i className="none">none</i><i className="gone">gone</i><input className="it" /></label>':
      'Seen',
  '<label>Pick <svg aria-label="colour" /><input className="it" /></label>':
      'Pick colour',
  '<label htmlFor="c">Label</label><input id="c" className="it" aria-label="Own" title="Tip" placeholder="Search" />':
      'Own',
  '<label htmlFor="d">Label</label><input id="d" className="it" aria-label=" " title="Tip" />':
      'Label',
  '<i id="e">First</i><i id="f" className="none">Second</i><input className="it" aria-labelledby="f e" aria-label="Own" />':
      'Second First',
  '<input id="g" className="it" aria-labelledby="g h" aria-label="Delete" /><p id="h">May</p>':
      'Delete May',
  '<input className="it" aria-labelledby="gone" aria-label="Own" />': 'Own',
  '<input className="it" title="Tip" placeholder="Search" />': 'Tip',
  '<input className="it" placeholder="Search" />': 'Search',
  '<input className="it" placeholder="Search" value="typed" />': 'Search',
  '<textarea className="it" placeholder="Notes" />': 'Notes',
  '<label><input type="checkbox" className="it" /> Agree</label>': 'Agree',
  '<label><input type="radio" className="it" /> Yes</label>': 'Yes',
  '<label>Volume <input type="range" className="it" /></label>': 'Volume',
  '<label>Day <input type="date" className="it" /></label>': 'Day',
  '<label>Ink <input type="color" className="it" /></label>': 'Ink',
  '<label>File <input type="file" className="it" /></label>': 'File',
  '<label>Month <select className="it"><option>May</option></select></label>':
      'Month',
  '<label>Days <select multiple className="it"><option>May</option></select></label>':
      'Days',
  '<p id="i">Note</p><div contentEditable aria-labelledby="i" className="it">x</div>':
      'Note',
  '<label htmlFor="j">Label</label><button id="j" className="it">Text</button>':
      'Label',
  '<button className="it" title="Tip">Text</button>': 'Text',
  '<button className="it"><svg aria-label="Delete" /></button>': 'Delete',
  '<p>See <a href="#x" className="it" onClick={() => 0}>the <b>plan</b></a> now</p>':
      'the plan',
};

void main() {
  final apps = LiveApps()..start();

  testWidgets('a screen reader hears each field of an App by the name it has '
      'in Chromium', (tester) async {
    final speech = tester.ensureSemantics();
    final heard = <String, String>{};
    for (final view in _names.keys) {
      final app = await apps.open(
        tester,
        '<main>$view</main>',
        css: '.none { display: none; } .gone { visibility: hidden; }',
      );
      final box = app.box('it');
      final focus = inputOf(tester).focusOf(
        view.contains('contentEditable')
            ? box.all.firstWhere((inner) => inner.tag == 'textarea')
            : box,
      );
      final part = find.byWidgetPredicate(
        (part) => part is Focus && part.focusNode == focus,
      );
      heard[view] = tester.getSemantics(part).label;
      await tester.pumpWidget(const SizedBox());
    }
    expect(heard, _names);
    speech.dispose();
  });
}
