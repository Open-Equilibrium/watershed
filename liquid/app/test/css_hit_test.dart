import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/cases.dart';
import 'css_conformance/page.dart';
import 'css_conformance/worker.dart';

final _seen = {
  'preserve-3d': {
    (147.5, 87.5): 'front',
    (72.5, 87.5): 'cube',
    (112.5, 227.5): 'front',
  },
  'backface': {(17.5, 32.5): 'back', (17.5, 82.5): 'shown'},
  'cube': {
    (102.5, 47.5): 'face v5',
    (52.5, 97.5): 'face v4',
    (97.5, 107.5): 'face v1',
  },
  'crossing-planes': {
    (82.5, 67.5): 'a',
    (122.5, 67.5): 'b',
    (57.5, 212.5): 'a',
    (112.5, 212.5): 'b',
    (107.5, 167.5): 'scene',
  },
  'cards-turned-in-space': {(22.5, 72.5): 'i', (57.5, 77.5): 'face back'},
  'a-turned-face-cut': {
    (82.5, 72.5): 'f',
    (57.5, 47.5): 'cube',
    (127.5, 92.5): 'i',
  },
  'a-group-turned-away': {(27.5, 27.5): 'page', (72.5, 122.5): 'page'},
  'groups-in-groups': {
    (67.5, 82.5): 'inner',
    (52.5, 152.5): 'outer',
    (62.5, 132.5): 'deep',
    (147.5, 132.5): 'near',
  },
};

void main() {
  testWidgets('a press reaches what Chromium shows there in space', (
    tester,
  ) async {
    final worker = (await tester.runAsync(AppWorker.start))!;
    for (final item in casesOf('transform')) {
      final points = _seen[item.name];
      if (points == null) continue;
      final names = [
        for (final tag in RegExp(
          r'<(\w+)( className="(.*?)")?',
        ).allMatches(item.view))
          tag[3] ?? tag[1],
      ];
      final files = filesOf(item);
      await tester.runAsync(() => worker.load(files));
      final page = CasePage(tester, worker, item, 400, dark: false, scale: 1);
      await page.open(files);
      final scene = tester.state<CssViewState>(find.byType(CssOpening)).scene;
      final found = {
        for (final (x, y) in points.keys)
          (x, y): switch (scene.hit(Offset(x, y))) {
            Box(id: final id?) => names[id - 1],
            _ => null,
          },
      };
      expect(found, points, reason: item.name);
      await page.close();
    }
    await tester.runAsync(() async => worker.stop());
  });
}
