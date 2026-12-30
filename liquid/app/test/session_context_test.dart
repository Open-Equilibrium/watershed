import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

BridgeReviewComment reviewOf(String text) => BridgeReviewComment(
  sectionId: 'turn:1',
  sectionTitle: 'Turn 1',
  filePath: 'src/app.rs',
  startIndex: 2,
  endIndex: 3,
  rangeLabel: '+3 to +4',
  text: text,
  diff: '+let a = 1;',
  fenceLanguage: 'diff',
);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late FakeAgentHost project;
  late SessionState state;

  setUp(() async {
    project = FakeAgentHost()
      ..agentList = [agentOf('release-watch', thread: 'thread-7')];
    project.session
      ..current = snapshotOf()
      ..chosen = choiceOf('gpt-6.1');
    state = SessionState(project)..chooseStartRoot(acmeRoot);
    await state.loadStart();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpEventQueue();
  });

  test('a draft send carries diff comments to the thread it starts', () async {
    final draft = SessionState(project)..chooseStartRoot(acmeRoot);
    await pumpEventQueue();
    await draft.loadStart();

    expect(
      await draft.thread.send(
        'Please fix it',
        reviewComments: [reviewOf('Rename this.')],
      ),
      isTrue,
    );

    expect(project.startReviewComments.single.text, 'Rename this.');
  });
}
