import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/details.dart';

import 'card_harness.dart';
import 'fake_backend.dart';

void main() {
  testWidgets('the card lists the repositories the thread changed, with their '
      'branch and changes, and the project scripts by name', (tester) async {
    final session = FakeSession()
      ..repositoryList = [
        BridgeRepository(
          name: 'api',
          repositoryPath: '/p/api',
          cwd: '/p/api',
          branch: 'api-work',
          isRepository: true,
          changedFiles: 2,
          insertions: 5,
          deletions: 1,
          pullRequest: 12,
        ),
      ]
      ..scriptList = [
        BridgeProjectScript(
          id: 'test',
          name: 'Test',
          icon: 'test',
          command: 'flutter test',
        ),
      ];
    await pumpCard(tester, session: session);

    expect(find.text('Repositories'), findsOneWidget);
    expect(find.text('api'), findsOneWidget);
    expect(find.text('api-work'), findsOneWidget);
    expect(find.text('#12'), findsOneWidget);
    expect(find.text('+5'), findsOneWidget);
    expect(find.text('−1'), findsOneWidget);
    expect(find.text('Project scripts'), findsOneWidget);
    expect(find.text('Test'), findsOneWidget);
  });
}
