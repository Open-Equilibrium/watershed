import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  testWidgets(
    'a flow Block keeps its laid-out height on the device and the next open starts at least as tall',
    (tester) async {
      const parts = [TextPart('Plan\nDays')];
      await kit.show(tester, parts);
      final view = kit.fake.views[kit.page]!.single;
      await tester.pump(const Duration(seconds: 2));
      final key = 'flow height/${view.id}';
      expect(double.parse(kit.fake.device[key]!), greaterThan(0));
      await tester.pumpWidget(const SizedBox());
      await kit.show(tester, parts, device: {key: '300'});
      expect(
        tester.getSize(find.byKey(ValueKey(view.id)).first).height,
        greaterThanOrEqualTo(300),
      );
    },
  );
}
