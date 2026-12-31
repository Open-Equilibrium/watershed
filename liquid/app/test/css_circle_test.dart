import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets('lines wrap around the curved edges of a floating illustration', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><div className="disc"/><p><span className="top">A</span><br/>B<br/>'
      '<span className="middle">C</span><br/>D<br/><span className="end">E</span></p></div>',
      css: '.disc { float:left; width:100px; height:100px; shape-outside:circle(50%); } p { font:20px/1 Ahem; margin:0; }',
    );
    final x = app.rect(app.box('disc')).left;
    expect(app.rect(app.box('middle')).left - x, closeTo(100, 1));
    expect(app.rect(app.box('top')).left - x, closeTo(90, 1));
    expect(app.rect(app.box('end')).left - x, closeTo(90, 1));
  });
}
