import 'package:flutter_test/flutter_test.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();

  testWidgets('a Block of a kind this Liquid cannot read names that kind', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Above'),
      const UnknownPart('video'),
    ]);
    expect(
      find.text('This “video” Block needs a newer version of Liquid.'),
      findsOneWidget,
    );
  });
}
