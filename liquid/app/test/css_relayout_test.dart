import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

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
