import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_input.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/live.dart';

typedef Restyle = ({String view, String from, String to});

const bar = '<i className="bar" />';
const nextBar = '<i className="bar next" />';
const cells = '<tr><td>$bar</td><td>$bar</td></tr>';
const table = '<tbody>$cells</tbody>';
const floated =
    '<tbody><tr><td>$bar</td><td><i className="bar move" /></td></tr></tbody>';

String pageOf(String inside) => '<main className="page">$inside$nextBar</main>';

Restyle hides(String view, String display) =>
    (view: pageOf(view), from: 'display: $display', to: 'display: none');

Restyle floats(String view) =>
    (view: pageOf(view), from: 'position: static', to: 'position: absolute');

const restyleCss =
    '.page { font: 10px/1 Ahem; margin: 0; } p { margin: 0; }'
    ' table { border-spacing: 0; } td { padding: 0; }'
    ' fieldset { border: 0; margin: 0; padding: 0; } legend { padding: 0; }'
    ' .bar { display: block; width: 30px; height: 10px; background: red; }'
    ' .next { background: blue; } .cell { display: table-cell; }'
    ' .odd { width: 40px; background: lime; } .framed { border: 6px solid lime; }'
    ' .edged { margin: 0 3px; border: 2px solid lime; padding: 1px 4px; } .raised { vertical-align: 30px; }'
    ' .thin { width: 90px; } .back { direction: rtl; text-align: justify; } .line { width: 60px; }'
    ' .held { position: relative; } .loose { position: absolute; }'
    ' .ink { background: red; } .inline { display: inline-table; }';

const times = [0.2, 0.5, 0.8, 1.2, 1.5, 1.8];

Scene sceneOf(WidgetTester tester) =>
    tester.state<CssViewState>(find.byType(CssOpening)).scene;

CssInput inputOf(WidgetTester tester) =>
    tester.state<CssViewState>(find.byType(CssOpening)).input;

Future<Uint8List> pixelsOf(WidgetTester tester) async {
  final page = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(const Key('page')),
  );
  final pixels = await tester.runAsync(() async {
    final image = await page.toImage();
    final bytes = await image.toByteData();
    image.dispose();
    return bytes!.buffer.asUint8List();
  });
  return pixels!;
}

Future<List<Uint8List>> moving(
  LiveApps apps,
  WidgetTester tester,
  Restyle item, {
  bool redrawn = false,
  String more = '',
}) async {
  final (:view, :from, :to) = item;
  await apps.open(
    tester,
    view,
    css:
        '$restyleCss $more .move { $from; animation: move 1s linear infinite; }'
        ' @keyframes move { 0%, 30% { $from; } 31%, 70% { $to; } 71%, 100% { $from; } }',
  );
  final scene = sceneOf(tester);
  final start = scene.now;
  final frames = <Uint8List>[];
  for (final time in times) {
    scene.step(start + time);
    if (redrawn) {
      final tree = tester.widget<CssView>(find.byType(CssView)).app.tree;
      scene.update(jsonDecode(jsonEncode(tree)) as Map<String, Object?>);
    }
    await tester.pump();
    frames.add(await pixelsOf(tester));
  }
  return frames;
}

Future<void> looksUnmoved(
  LiveApps apps,
  WidgetTester tester,
  Restyle item, {
  String more = '',
}) async {
  final moved = await moving(apps, tester, item, more: more);
  final unlike = <String>[];
  for (final (look, turns) in [
    (item.from, const [0, 2, 3, 5]),
    (item.to, const [1, 4]),
  ]) {
    await apps.open(
      tester,
      item.view,
      css: '$restyleCss $more .move { $look; }',
    );
    final still = await pixelsOf(tester);
    for (final turn in turns) {
      if (!listEquals(moved[turn], still)) {
        unlike.add('pixels at ${times[turn]}');
      }
    }
  }
  expect(unlike, isEmpty);
}
