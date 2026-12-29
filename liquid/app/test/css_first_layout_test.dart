import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';
import 'css_restyle.dart';

const _css =
    '$restyleCss .port { height: 100px; overflow: auto; position: relative; } .in { height: 400px; }';

void main() {
  final apps = LiveApps()..start();
  for (final (name, early, late) in const [
    ('hides', 'display: none', 'display: block'),
    ('is invisible', 'visibility: hidden', 'visibility: visible'),
    ('floats above', 'position: absolute', 'position: static'),
    ('is padded', 'padding: 20px', 'padding: 0'),
  ]) {
    testWidgets('a box that $name from its first layout', (tester) async {
      Future<Uint8List> shot(String css) async {
        await apps.open(
          tester,
          '<main className="page"><div className="port"><div className="in"><div className="flip">word$bar<p>words</p></div>$nextBar</div></div></main>',
          css: '$_css $css',
        );
        return pixelsOf(tester);
      }

      final other = await shot('');
      final still = await shot('.flip { $early; }');
      expect(listEquals(other, still), isFalse);
      final moved = await shot(
        '.flip { animation: flip linear both; animation-timeline: scroll(nearest); }'
        ' @keyframes flip { 0%, 30% { $early; } 31%, 100% { $late; } }',
      );
      expect(listEquals(moved, still), isTrue);
    });
  }
}
