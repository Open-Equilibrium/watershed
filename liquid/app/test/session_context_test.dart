import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

BridgePreviewAnnotation annotationOf(String comment) => BridgePreviewAnnotation(
  pageUrl: 'http://localhost:3000/',
  pageTitle: 'Home',
  comment: comment,
  elements: [
    BridgePreviewElement(
      id: 'element-1',
      selector: 'h1',
      tagName: 'h1',
      htmlPreview: '<h1>Hi</h1>',
      styles: 'color: red',
      rect: BridgePreviewRect(x: 0, y: 0, width: 100, height: 40),
    ),
  ],
  regionCount: 0,
  strokeCount: 0,
  styleChanges: const [],
);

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

  test(
    'send passes browser annotations to the agent with the message',
    () async {
      expect(
        await state.thread.send(
          'Please fix it',
          previewAnnotations: [annotationOf('Make this larger.')],
        ),
        isTrue,
      );

      expect(
        project.session.previewAnnotations.single.comment,
        'Make this larger.',
      );
    },
  );

  test(
    'a draft send carries browser annotations and diff comments to the thread it starts',
    () async {
      final draft = SessionState(project)..chooseStartRoot(acmeRoot);
      await draft.loadStart();

      expect(
        await draft.thread.send(
          'Please fix it',
          reviewComments: [reviewOf('Rename this.')],
          previewAnnotations: [annotationOf('Make this larger.')],
        ),
        isTrue,
      );

      expect(project.startReviewComments.single.text, 'Rename this.');
      expect(
        project.startPreviewAnnotations.single.comment,
        'Make this larger.',
      );
    },
  );

  test('a browser annotation does not go to another agent', () async {
    expect(
      await state.thread.send(
        '@release-watch is main green?',
        previewAnnotations: [annotationOf('Make this larger.')],
      ),
      isFalse,
    );

    expect(
      project.calls.where((call) => call.startsWith('agent mention')),
      isEmpty,
    );
    expect(project.session.previewAnnotations, isEmpty);
  });
}
