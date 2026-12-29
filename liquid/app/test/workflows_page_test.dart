import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/workflows_page.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/rust/api/workflows.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

WorkflowRunSummary runOf(String id, String status) => WorkflowRunSummary(
  runId: id,
  workflow: 'triage',
  title: 'Triage $id',
  status: status,
  detail: status == 'paused' ? 'Build broke' : null,
  started: '2026-12-06T09:00:00.000Z',
  updated: '2026-12-06T09:30:00.000Z',
  ended: status == 'completed' ? '2026-12-06T10:00:00.000Z' : null,
);

WorkflowStepEntry stepOf(
  String name,
  String status, {
  int attempts = 1,
  int? ahead,
}) => WorkflowStepEntry(
  name: name,
  kind: 'step',
  status: status,
  attempts: attempts,
  detail: null,
  ahead: ahead,
);

BridgeWorkflowDetail detailOf(
  WorkflowRunSummary run, {
  List<WorkflowStepEntry> steps = const [],
  List<BridgeWorkflowQuestion> questions = const [],
  String? resumesAt,
  bool retired = false,
}) => BridgeWorkflowDetail(
  run: run,
  steps: steps,
  questions: questions,
  resumesAt: resumesAt,
  retired: retired,
);

BridgeWorkflowQuestion questionOf(String runId) => BridgeWorkflowQuestion(
  runId: runId,
  name: 'approve',
  title: 'Ship it?',
  choices: const [
    BridgeWorkflowChoice(
      value: 'yes',
      shown: 'yes',
      description: 'Ship now',
      requireReason: false,
    ),
    BridgeWorkflowChoice(
      value: 'no',
      shown: 'no',
      description: null,
      requireReason: true,
    ),
  ],
  asked: '2026-12-06T09:00:00.000Z',
);

void main() {
  late bool labsOpened;
  late ValueNotifier<Object?> settings;

  Future<FakeAgentHost> pumpPage(
    WidgetTester tester, {
    List<WorkflowRunSummary> runs = const [],
    List<BridgeWorkflowQuestion> questions = const [],
    bool on = true,
  }) async {
    labsOpened = false;
    settings = ValueNotifier(null);
    addTearDown(settings.dispose);
    final host = FakeAgentHost()
      ..workflowInbox = BridgeWorkflowInbox(runs: runs, questions: questions)
      ..hostSettingsValue = patchedHostSettings(
        settings: FakeAgentHost().hostSettingsValue,
        patch: BridgeHostSettingsPatch(settleAfterOff: false, workflows: on),
      );
    final state = SessionState(host);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: WorkflowsPage(
          state: state,
          onClose: () {},
          onOpenLabs: () => labsOpened = true,
          settings: settings,
        ),
      ),
    );
    return host;
  }

  testWidgets(
    'the Workflows page lists the runs, filters them to the active or ended '
    'ones, and opens a run to its steps',
    (tester) async {
      final host = await pumpPage(
        tester,
        runs: [runOf('run-1', 'running'), runOf('run-2', 'completed')],
      );
      expect(host.calls, ['workflows']);
      expectOne(find.text('Triage run-1'));
      await tap(tester, find.text('Ended'));
      expectNone(find.text('Triage run-1'));
      expectOne(find.text('Triage run-2'));
      host.workflowDetail = detailOf(
        runOf('run-2', 'completed'),
        steps: [
          const WorkflowStepEntry(
            name: 'review',
            kind: 'ask',
            status: 'completed',
            attempts: 2,
            detail: 'Looks fine',
            ahead: null,
          ),
        ],
      );
      await tap(tester, find.text('Triage run-2'));
      expect(host.calls.last, 'workflow run-2');
      expectOne(find.text('review'));
      expectOne(find.text('Looks fine'));
      expectNone(find.text('Stop'));
      await tap(tester, find.byTooltip('Back to the list'));
      expectOne(find.text('Triage run-2'));
    },
  );

  testWidgets(
    'while Workflows are off the page says so and links to Settings → Labs, '
    'and turning them off again turns the open page off',
    (tester) async {
      final host = await pumpPage(tester, on: false);
      Future<void> turn(bool on) async {
        settings.value = 'labs';
        host.hostSettingsValue = patchedHostSettings(
          settings: host.hostSettingsValue,
          patch: BridgeHostSettingsPatch(settleAfterOff: false, workflows: on),
        );
        settings.value = null;
        await tester.pumpAndSettle();
      }

      expectOne(find.text('Workflows are off'));
      expect(host.calls, isNot(contains('workflows')));
      await tap(tester, find.text('Settings → Labs'));
      expect(labsOpened, isTrue);
      await turn(true);
      expectNone(find.text('Workflows are off'));
      expect(host.calls, contains('workflows'));
      await turn(false);
      expectOne(find.text('Workflows are off'));
    },
  );

  testWidgets(
    'Needs you answers a question with a click, asks for a required reason '
    'first, re-reads the runs, and ends with the queue clear',
    (tester) async {
      final host = await pumpPage(
        tester,
        runs: [runOf('run-1', 'waiting')],
        questions: [questionOf('run-1')],
      );
      await tap(tester, find.text('Needs you'));
      expectOne(find.text('Ship it?'));
      expectOne(find.text('Ship now'));
      await tap(tester, find.text('no'));
      expectOne(find.text('no needs a reason. Write it, then press ⌘ Enter'));
      expect(host.calls.where((call) => call.startsWith('answer')), isEmpty);
      host.workflowError = StateError('refused');
      await tester.enterText(
        find.byKey(const ValueKey('reason run-1 approve')),
        'Not ready',
      );
      await tester.sendKeyDownEvent(.metaLeft);
      await tester.sendKeyEvent(.enter);
      await tester.sendKeyUpEvent(.metaLeft);
      await tester.pumpAndSettle();
      expect(host.calls.last, 'answer run-1 approve no Not ready');
      expectOne(
        find.text(
          'Not answered: Bad state: refused. Nothing changed; try again.',
        ),
      );
      host
        ..workflowError = null
        ..workflowInbox = BridgeWorkflowInbox(
          runs: [runOf('run-1', 'running')],
          questions: const [],
        );
      await tap(tester, find.text('yes'));
      expect(host.calls.sublist(host.calls.length - 2), [
        'answer run-1 approve yes Not ready',
        'workflows',
      ]);
      expectOne(find.text('Answered yes. The run goes on without you.'));
      expectOne(find.text('Queue clear.'));
    },
  );

  testWidgets('a question asked again after its answer can be answered again', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      runs: [runOf('run-1', 'waiting')],
      questions: [questionOf('run-1')],
    );
    await tap(tester, find.text('Needs you'));
    host.workflowInbox = BridgeWorkflowInbox(
      runs: [runOf('run-1', 'waiting')],
      questions: [
        BridgeWorkflowQuestion(
          runId: 'run-1',
          name: 'approve',
          title: 'Ship it?',
          choices: questionOf('run-1').choices,
          asked: '2026-12-06T09:40:00.000Z',
        ),
      ],
    );
    await tap(tester, find.text('yes'));
    expectOne(find.text('Answered yes. The run goes on without you.'));
    expectOne(find.text('Click a choice.'));
    expectNone(find.text('Queue clear.'));
  });

  testWidgets('Needs you with no question says nothing waits on you', (
    tester,
  ) async {
    await pumpPage(tester, runs: [runOf('run-1', 'running')]);
    await tap(tester, find.text('Needs you'));
    expectOne(find.text('Nothing waits on you.'));
  });

  testWidgets(
    'a paused run says where and why it paused, resumes, and shows how far a '
    'queued step waits',
    (tester) async {
      final host = await pumpPage(tester, runs: [runOf('run-1', 'paused')]);
      host.workflowDetail = detailOf(
        runOf('run-1', 'paused'),
        steps: [
          stepOf('fetch', 'completed'),
          stepOf('build', 'failed', attempts: 2),
          stepOf('deploy', 'queued', ahead: 2),
        ],
      );
      await tap(tester, find.text('Triage run-1'));
      expectOne(find.text('Paused at build'));
      expectOne(find.textContaining('waits for you to resume it'));
      expectOne(find.text('Build broke'));
      expectOne(
        find.text(
          'Only the failed step runs again; what finished before it is kept.',
        ),
      );
      expectOne(find.text('step · queued, 2 ahead'));
      await tap(tester, find.text('Resume'));
      expect(host.calls.sublist(host.calls.length - 2), [
        'resume run-1',
        'workflow run-1',
      ]);
    },
  );

  testWidgets('Stop cancels an active run after confirming', (tester) async {
    final host = await pumpPage(tester, runs: [runOf('run-1', 'running')]);
    host.workflowDetail = detailOf(runOf('run-1', 'running'));
    await tap(tester, find.text('Triage run-1'));
    await tap(tester, find.byTooltip('Cancel run'));
    expectOne(
      find.text(
        'Cancel Triage run-1? Its agents stop and the run cannot be resumed.',
      ),
    );
    await tap(tester, find.text('Cancel'));
    expect(host.calls, isNot(contains('cancel run-1')));
    await tap(tester, find.byTooltip('Cancel run'));
    await tap(tester, find.text('Cancel run'));
    expect(host.calls.sublist(host.calls.length - 2), [
      'cancel run-1',
      'workflow run-1',
    ]);
  });

  test('a paused run tells when it goes on', () {
    final now = DateTime.utc(2026, 12, 6, 10);
    final paused = runOf('run-1', 'paused');
    expect(pausedNext(detailOf(paused), now), 'waits for you to resume it');
    expect(
      pausedNext(detailOf(paused, resumesAt: '2026-12-06T10:05:00.000Z'), now),
      'tries again by itself in 5m 00s',
    );
    expect(
      pausedNext(detailOf(paused, resumesAt: '2026-12-06T09:59:00.000Z'), now),
      'about to try again by itself',
    );
    expect(
      pausedNext(detailOf(paused, retired: true), now),
      'cannot go on until its workflow version is registered again',
    );
  });

  group('Definitions', () {
    final source = find.byKey(const ValueKey('workflow source'));
    const files = BridgeWorkflowDefinitions(
      directory: '/home/.t3/workflows',
      single: false,
      files: [
        BridgeWorkflowFile(
          name: 'ship.ts',
          shownName: 'ship.ts',
          source: 'export default ship;\n',
          workflows: ['ship@1', 'release@2'],
          problems: [],
        ),
        BridgeWorkflowFile(
          name: 'broken.ts',
          shownName: 'broken.ts',
          source: 'export {\n',
          workflows: [],
          problems: [WorkflowProblem(message: 'Unexpected token', line: 3)],
        ),
      ],
      problems: [],
    );

    testWidgets(
      'list the files with their workflows and open one that does not load',
      (tester) async {
        final host = await pumpPage(tester)
          ..workflowFiles = files;
        await tap(tester, find.text('Definitions'));
        expect(host.calls.last, 'workflow files');
        expectOne(find.textContaining('/home/.t3/workflows'));
        expectOne(find.text('ship, release'));
        expectOne(find.text('Defines no workflows'));
        expectOne(find.text('Does not load'));
        await tap(tester, find.text('broken.ts'));
        expectOne(
          find.text(
            'The file on disk does not load. The last version that did keeps running.',
          ),
        );
        expectOne(find.text('Line 3: Unexpected token'));
        final field = linesIn(tester, source);
        expect(
          field.widget.look!(0, field.lines).pieces.first.style?.color,
          tester.element(source).ws.synKw,
        );
      },
    );

    testWidgets(
      'a new file is written and saved, and a refused save says nothing changed',
      (tester) async {
        final host = await pumpPage(tester)
          ..workflowFiles = files;
        await tap(tester, find.text('Definitions'));
        await tap(tester, find.text('New file'));
        await tester.enterText(
          find.byKey(const ValueKey('workflow file name')),
          'deploy',
        );
        await tap(tester, find.text('Create'));
        expectOne(find.text('deploy.ts'));
        await enterCode(tester, source, 'export default deploy;\n');
        await tester.pumpAndSettle();
        expectOne(find.text('Unsaved changes'));
        host.workflowWrite = const WorkflowWrite(
          changed: false,
          problems: [WorkflowProblem(message: 'Bad', line: 1)],
        );
        await tap(tester, find.text('Save'));
        expect(host.calls.last, 'save workflow deploy.ts');
        expectOne(find.text('Not saved. Nothing changed on the server.'));
        expectOne(find.text('Line 1: Bad'));
        expectOne(find.text('Unsaved changes'));
        host.workflowWrite = const WorkflowWrite(changed: true, problems: []);
        await chord(tester, .metaLeft, .keyS);
        expect(host.calls.sublist(host.calls.length - 2), [
          'save workflow deploy.ts',
          'workflow files',
        ]);
        expectOne(find.text('Saved and running'));
      },
    );

    testWidgets('a file is deleted after confirming, and a delete that did not reload '
        'says so on the list', (tester) async {
      final host = await pumpPage(tester)
        ..workflowFiles = files
        ..workflowWrite = const WorkflowWrite(
          changed: true,
          problems: [WorkflowProblem(message: 'Still loading')],
        );
      await tap(tester, find.text('Definitions'));
      await tap(tester, find.text('ship.ts'));
      expect(codeIn(tester, source).text, 'export default ship;\n');
      await tap(tester, find.text('Delete'));
      expectOne(
        find.text(
          'Delete ship.ts? The workflows it defines can no longer be started.',
        ),
      );
      await tap(tester, find.text('Cancel'));
      expect(host.calls, isNot(contains('delete workflow ship.ts')));
      await tap(tester, find.text('Delete'));
      await tap(tester, find.text('Delete file'));
      expect(host.calls, contains('delete workflow ship.ts'));
      expectOne(find.text('New file'));
      expectOne(find.text('Deleted, but what runs has not caught up yet.'));
      expectOne(find.text('Still loading'));
    });

    testWidgets('a draft stays with the host whose file was edited', (
      tester,
    ) async {
      await pumpPage(tester).then((host) => host.workflowFiles = files);
      final state = tester
          .widget<WorkflowsPage>(find.byType(WorkflowsPage))
          .state;
      await tap(tester, find.text('Definitions'));
      await tap(tester, find.text('ship.ts'));
      await enterCode(tester, source, 'export default draft;\n');
      await tester.pumpAndSettle();
      final other = FakeAgentHost()..workflowFiles = files;
      await state.addHost('other', other);
      await state.startOn('other');
      state.chooseStartRoot(acmeRoot);
      await pumpApp(
        tester,
        Scaffold(
          body: WorkflowsPage(
            key: const ValueKey('other host'),
            state: state,
            onClose: () {},
          ),
        ),
      );
      await tap(tester, find.text('Definitions'));
      await tap(tester, find.text('ship.ts'));
      expect(codeIn(tester, source).text, 'export default ship;\n');
      expectNone(find.text('Unsaved changes'));
    });

    testWidgets(
      'a file that changed on disk is neither overwritten nor deleted '
      'until a person chose one of the two',
      (tester) async {
        final host = await pumpPage(tester)
          ..workflowFiles = files;
        void onDisk(String? text) =>
            host.workflowFiles = BridgeWorkflowDefinitions(
              directory: files.directory,
              single: false,
              files: [
                if (text != null)
                  BridgeWorkflowFile(
                    name: 'ship.ts',
                    shownName: 'ship.ts',
                    source: text,
                    workflows: const [],
                    problems: const [],
                  ),
              ],
              problems: const [],
            );
        void refused(String state) {
          expectOne(find.textContaining('The file $state on disk'));
          expect(host.calls.join(), isNot(contains(RegExp('(save|delete) '))));
        }

        await tap(tester, find.text('Definitions'));
        await tap(tester, find.text('ship.ts'));
        await enterCode(tester, source, 'mine');
        await tester.pumpAndSettle();
        onDisk('theirs');
        await tap(tester, find.text('Save'));
        refused('changed');
        await tap(tester, find.text('Definitions'));
        await tap(tester, find.text('ship.ts'));
        expect(codeIn(tester, source).text, 'mine');
        await tap(tester, find.text('Save'));
        refused('changed');
        await tap(tester, find.text('Keep mine'));
        await tap(tester, find.text('Save'));
        expect(host.calls, contains('save workflow ship.ts'));
        expectOne(find.text('Saved and running'));

        host.calls.clear();
        onDisk('newer');
        await tap(tester, find.text('Delete'));
        await tap(tester, find.text('Delete file'));
        refused('changed');
        expect(codeIn(tester, source).text, 'mine');
        await tap(tester, find.text('Show new version'));
        expect(codeIn(tester, source).text, 'newer');
        expectNone(find.text('Unsaved changes'));

        await enterCode(tester, source, 'mine');
        await tester.pumpAndSettle();
        onDisk(null);
        await tap(tester, find.text('Save'));
        refused('was deleted');
        expect(codeIn(tester, source).text, 'mine');
        await tap(tester, find.text('Discard mine'));
        expectOne(find.text('New file'));
      },
    );

    testWidgets('an edited file keeps its draft after leaving it', (
      tester,
    ) async {
      final host = await pumpPage(tester)
        ..workflowFiles = files;
      await tap(tester, find.text('Definitions'));
      await tap(tester, find.text('ship.ts'));
      await enterCode(tester, source, 'export default draft;\n');
      await tester.pumpAndSettle();
      await tap(tester, find.text('Workflows'));
      await tap(tester, find.text('Definitions'));
      await tap(tester, find.text('ship.ts'));
      expect(codeIn(tester, source).text, 'export default draft;\n');
      expectOne(find.text('Unsaved changes'));
      await tap(tester, find.text('Save'));
      expect(host.calls, contains('save workflow ship.ts'));
      await tap(tester, find.text('Definitions'));
      await tap(tester, find.text('ship.ts'));
      expect(codeIn(tester, source).text, 'export default ship;\n');
    });
  });

  testWidgets('a run opened while another one is being cancelled still loads', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      runs: [runOf('run-1', 'running'), runOf('run-2', 'running')],
    );
    host.workflowDetail = detailOf(runOf('run-1', 'running'));
    await tap(tester, find.text('Triage run-1'));
    final cancelling = host.gates['cancelWorkflow'] = Completer<void>();
    await tap(tester, find.byTooltip('Cancel run'));
    await tap(tester, find.text('Cancel run'));
    await tap(tester, find.byTooltip('Back to the list'));
    final reading = host.gates['workflow'] = Completer<void>();
    host.workflowDetail = detailOf(
      runOf('run-2', 'running'),
      steps: [stepOf('review', 'running')],
    );
    await tester.tap(find.text('Triage run-2'));
    await tester.pump();
    cancelling.complete();
    await tester.pump();
    reading.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('review'));
    expect(host.calls.where((call) => call == 'workflow run-1'), hasLength(1));
  });
}
