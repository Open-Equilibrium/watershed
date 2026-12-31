import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  testWidgets('a Page that was left keeps nothing to finish when quitting', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Above'),
      TablePart(expenses),
      const CodePart('final one = 1;'),
      const CalculationPart([
        LineSetup(label: 'One', formula: '1', style: .plain),
      ]),
    ]);
    final area = kit.core.areas.single.id;
    final other = kit.change(mutation(.createPage, area: area, text: 'Other'));
    Future<int> heldAfter(String page) async {
      kit.workspace.open.value = OpenPage(area, page);
      await tester.pumpAndSettle();
      return kit.workspace.finishing.length;
    }

    final left = await heldAfter(other.page!);
    expect(await heldAfter(kit.page), greaterThan(left));
    expect(await heldAfter(other.page!), left);
    expect(await heldAfter(kit.page), greaterThan(left));
    expect(await heldAfter(other.page!), left);
  });
}
