import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_dialogs.dart';
import 'package:liquid/src/agent/citation_comment.dart';
import 'package:liquid/src/agent/file_picker.dart';
import 'package:liquid/src/agent/image_drawing.dart';
import 'package:liquid/src/agent/publish_dialog.dart';
import 'package:liquid/src/agent/pull_request_lookup.dart';
import 'package:liquid/src/agent/routine_dialog.dart';
import 'package:liquid/src/agent/side_chat.dart';
import 'package:liquid/src/agent/workflow_ask.dart';
import 'package:liquid/src/dialog_form.dart';
import 'package:liquid/src/pasted_keys/key_pastes.dart';
import 'package:liquid/src/rust/api/workflows.dart';
import 'package:liquid/src/session/agents_state.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings/host_settings_pane.dart';
import 'package:liquid/src/settings/projects_pane.dart';
import 'package:liquid/src/workspace/task_field.dart';

import 'capabilities_kit.dart';
import 'chat_kit.dart';
import 'comment_fields_kit.dart';
import 'commit_dialog_test.dart' show openCommit;
import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

import 'pasted_keys_kit.dart';

typedef _Open = Future<Finder> Function(WidgetTester tester);

Finder _key(String key) => find.byKey(Key(key));

_Open _shown(
  Finder field,
  Widget Function(BuildContext context) build, {
  double width = 400,
}) => (tester) async {
  await pumpApp(
    tester,
    Scaffold(
      body: Center(
        child: SizedBox(
          width: width,
          child: Builder(builder: build),
        ),
      ),
    ),
  );
  return field;
};

_Open _asked(Finder field, void Function(BuildContext context) ask) =>
    (tester) async {
      await pumpApp(
        tester,
        Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => ask(context),
              child: const Text('Ask'),
            ),
          ),
        ),
      );
      await tap(tester, find.text('Ask'));
      return field;
    };

final _asksKeys = <String, _Open>{
  'message': (tester) async {
    await showChat(tester);
    return _key('composer');
  },
  'side chat': (tester) async {
    await showTwoThreads(tester);
    await typeInto(tester, _key('composer'), '/side why?');
    await key(tester, .enter);
    return inside(find.byType(SideChatPane), _key('composer'));
  },
  'answer': (tester) async {
    await showChat(
      tester,
      requests: [
        questionsOf('q1', [questionOf('token', 'Which token?')]),
      ],
    );
    await tester.pump(const Duration(milliseconds: 500));
    return _key('answer');
  },
  'queued message': (tester) async {
    await showChat(tester, turns: [runningTurn(1), queuedTurn(2, 'Later')]);
    await tap(tester, find.byTooltip('Edit in the composer'));
    return _key('composer');
  },
};

final _leavesKeysOut = <String, _Open>{
  'thread name': (tester) async {
    await showChat(tester);
    await tap(tester, find.byTooltip('Thread menu'));
    await tap(tester, find.text('Rename thread'));
    return _key('rename field');
  },
  for (final MapEntry(key: name, value: open) in commentFields.entries)
    name: (tester) async => (await open(tester)).field,
  ...editedFields,
  'branch name': (tester) async {
    await showChat(tester);
    await tap(tester, _key('branch-chevron'));
    return _key('branch-search');
  },
  'commit message': (tester) async {
    await openCommit(tester, [fileOf('a.dart')]);
    return find.byType(TextField);
  },
  'citation comment': _asked(
    _key('Comment (optional) field'),
    (context) => askCitationComment(context, null),
  ),
  'workflow answer': _shown(
    find.byType(TextField),
    (_) => WorkflowAsk(
      state: SessionState(null),
      question: const BridgeWorkflowQuestion(
        runId: 'run-1',
        name: 'approve',
        title: 'Ship it?',
        choices: [],
        asked: '2026-12-06T09:00:00.000Z',
      ),
      runTitle: null,
      onAnswer: (_, _) async => null,
    ),
  ),
  'agent text': (tester) async {
    final host = FakeAgentHost()..instructionsText = '';
    final state = SessionState(host);
    addTearDown(state.dispose);
    return _asked(
      _key('Instructions field'),
      (context) => showEditInstructions(
        context,
        state.agents,
        HostAgent(host: host, address: null, agent: agentOf('Scout')),
      ),
    )(tester);
  },
  for (final part in ['title', 'prompt'])
    'scheduled task’s $part': _shown(
      _key('routine-$part'),
      (_) => RoutineDialog(
        title: 'New task',
        action: 'Create',
        save: (_, _) async => null,
      ),
      width: 700,
    ),
  'command center': (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const []);
    await chord(tester, .metaLeft, .keyK);
    return inside(_key('command center'), find.byType(TextField));
  },
  'label on a picture': (tester) async {
    final recorder = ui.PictureRecorder();
    Canvas(recorder).drawColor(const Color(0xffffffff), .src);
    final picture = recorder.endRecording();
    final image = (await tester.runAsync(() => picture.toImage(400, 400)))!;
    final drawing = ImageDrawing(image, themeColor: const Color(0xff000000));
    addTearDown(drawing.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: DrawingSurface(drawing: drawing, name: 'shot.png'),
      ),
    );
    drawing.choose(.text);
    await tap(tester, _key('drawing surface'));
    return _key('drawing label');
  },
  for (final part in ['name', 'command'])
    'project action $part': (tester) async {
      final host = FakeAgentHost()..projectList = const [acmeGitProject];
      await pumpApp(tester, Scaffold(body: ProjectsPane(host: host)));
      await tap(tester, find.text('Add action'));
      return _key('action-$part');
    },
  'file picker': _shown(
    _key('file picker'),
    (_) => FilePicker(git: FakeGit(), onOpen: (_) {}, onClose: () {}),
    width: 600,
  ),
  'publish repository': (tester) async {
    final state = SessionState(FakeAgentHost());
    addTearDown(state.dispose);
    return _asked(
      find.byType(TextField),
      (context) => showPublishDialog(context, state, FakeGit(), gitStatusOf()),
    )(tester);
  },
  'pull request checkout': (tester) async {
    final lookup = PullRequestLookup(FakeGit(), singular: 'pull request');
    addTearDown(lookup.dispose);
    return _shown(
      find.byType(TextField),
      (_) => PullRequestLookupField(
        lookup: lookup,
        hint: 'PR',
        enabled: true,
        onSubmitted: () {},
      ),
    )(tester);
  },
  'instructions in Settings': _shown(
    find.byType(TextField),
    (_) => CommitTextField(value: '', maxLines: 4, onCommit: (_) {}),
  ),
  'description of a skill': (tester) async {
    await CapsKit().show(tester);
    await tap(tester, inSidebar('budget-check'));
    return _key('skill description');
  },
  'task of an Automation': (tester) async {
    final text = TextEditingController();
    addTearDown(text.dispose);
    return _shown(
      find.byType(TextField),
      (_) => TaskField(controller: text, fields: const [], onFocus: (_) {}),
    )(tester);
  },
  'description of a capability': (tester) async {
    final text = TextEditingController();
    addTearDown(text.dispose);
    return _shown(
      _key('Description field'),
      (_) => DialogField(label: 'Description', controller: text),
    )(tester);
  },
};

void main() {
  setUp(readPlainMarkdown);

  final keys = 'A_KEY=${fakeKey()}\nB_KEY=${fakeKey('2')}\n';

  for (final (rows, chips) in [(_asksKeys, true), (_leavesKeysOut, false)]) {
    for (final MapEntry(key: name, value: open) in rows.entries) {
      testWidgets('key lines pasted into the $name never become its text', (
        tester,
      ) async {
        final field = await open(tester);
        String text() => textIn(tester, field).controller.text;
        for (final fromMenu in [false, true]) {
          await typeInto(tester, field, '');
          await pasteInto(tester, field, '${keys}Go on', fromMenu: fromMenu);
          expect(text(), 'Go on');
          if (chips) {
            expect(keyChip('A_KEY'), findsWidgets);
            expect(keyChip('B_KEY'), findsWidgets);
          } else {
            expect(find.text(keyLeftOut), findsOneWidget);
          }
        }
        await typeInto(tester, field, '');
        await typeInto(tester, field, fakeKey());
        expect(text(), isEmpty);
        await typeInto(tester, field, '');
        await pasteInto(tester, field, fakeKey(), plain: true);
        expect(text(), fakeKey());
      }, variant: TargetPlatformVariant.only(.macOS));
    }
  }
}
