import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';

import 'css_kit.dart';

void main() {
  test('editing text moves later rows without sizing their images again', () {
    var reads = 0;
    final scene = Scene(
      AppInk(
        fonts: CssFonts(),
        images: (_) {
          reads++;
          return null;
        },
      ),
    );
    addTearDown(scene.dispose);
    final rows = [for (var i = 0; i < 20; i++) el('img', 0, 0)];
    double change(String text, {String color = '#000'}) {
      scene.update({
        ...el('div', 0, 0, [
          el('p', 0, 0, [text]),
          ...rows,
        ]),
        'css': {
          'styles': [
            {'display': 'block', 'font-size': 12, 'color': color},
          ],
        },
      });
      scene.layout(100);
      return scene.root!.children.last.pos.dy;
    }

    final top = change('one');
    expect(reads, rows.length);
    reads = 0;
    expect(change('one two three four five six seven'), greaterThan(top));
    expect(change('two', color: '#f00'), top);
    expect(reads, 0);
  });
}
