import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/theme/icons.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _group = find.byKey(const Key('tool group'));

BridgeToolUse _use(
  BridgeToolAction action, {
  List<String> files = const [],
  BridgeFileOperation? operation,
  String? label,
  String? program,
  String? tool,
  String? act,
  String? source,
  bool integration = false,
}) => BridgeToolUse(
  action: action,
  files: files,
  operation: operation,
  label: label,
  program: program,
  tool: tool,
  act: act,
  source: source,
  integration: integration,
);

BridgeToolUse _edits(String path, [BridgeFileOperation? operation]) =>
    _use(BridgeToolAction.edit, files: [path], operation: operation);

BridgeToolUse _t3(String tool, {String? act}) =>
    _use(BridgeToolAction.other, tool: 'mcp__t3-code__$tool', act: act);

const _command = BridgeToolUse(
  action: BridgeToolAction.command,
  files: [],
  program: 'npm',
  integration: false,
);

var _ids = 100;

BridgeItem _step(
  BridgeToolUse used, {
  int? id,
  bool ended = true,
  bool failed = false,
  bool stopped = false,
  bool declined = false,
}) => item(
  id ?? _ids++,
  used.action == BridgeToolAction.command
      ? BridgeItemKind.commandExecution
      : used.action == BridgeToolAction.edit
      ? BridgeItemKind.fileChange
      : BridgeItemKind.dynamicToolCall,
  tool: used.tool,
  target: used.action == BridgeToolAction.command ? 'npm test --all' : null,
  used: used,
  ended: ended,
  failed: failed,
  stopped: stopped || declined,
  declined: declined,
);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester,
    List<BridgeItem> steps, {
    bool running = false,
    List<BridgeTranscriptItem> before = const [],
    List<BridgeRequest> requests = const [],
  }) => showChat(
    tester,
    transcript: [
      userMessage(1, 'Go'),
      ...before,
      for (final step in steps) chatItem(step, 1, ''),
    ],
    turns: [if (running) runningTurn(1)],
    requests: requests,
  );

  testWidgets('a step says what it did in T3 Code’s words, with the file '
      'relative to the project', (tester) async {
    const create = BridgeFileOperation.create;
    const edit = BridgeFileOperation.edit;
    for (final (step, label) in [
      (_step(_edits('$acmeRoot/lib/a.dart', create)), 'Created lib/a.dart'),
      (_step(_edits('lib/a.dart', edit)), 'Edited lib/a.dart'),
      (_step(_edits('a.dart', edit), failed: true), 'Failed to edit a.dart'),
      (_step(_edits('a.dart', edit), declined: true), 'Declined · a.dart'),
      (_step(_edits('a.dart')), 'Changed 1 file'),
      (
        _step(_use(BridgeToolAction.read, files: ['$acmeRoot/a', 'b', 'c'])),
        'Read a +2 more',
      ),
      (_step(_use(BridgeToolAction.read)), 'Read file'),
      (
        _step(_use(BridgeToolAction.codeSearch, label: 'Searched x in lib')),
        'Searched x in lib',
      ),
      (_step(_command), 'npm test --all'),
      (_step(_use(BridgeToolAction.command, label: 'Run tests')), 'Run tests'),
      (
        _step(
          _use(BridgeToolAction.command, label: 'Run tests'),
          stopped: true,
        ),
        'Stopped · Run tests',
      ),
      (_step(_t3('delegate_task')), 'Delegated a child task'),
      (
        _step(_t3('preview_act', act: 'click'), failed: true),
        'Failed to click in the preview browser',
      ),
      (
        _step(_use(BridgeToolAction.other, label: 'resize image completed')),
        'Resize image',
      ),
    ]) {
      await show(tester, [step]);
      expectOne(find.text(label));
    }
    await show(tester, [
      item(7, BridgeItemKind.dynamicToolCall, tool: 'later kind', ended: true),
    ]);
    expectOne(find.text('Later kind'));
  });

  testWidgets('a group sums up its steps: the two that matter most, then a '
      'count of the rest', (tester) async {
    final read = _use(BridgeToolAction.read, files: ['a.dart']);
    final docs = _use(
      BridgeToolAction.other,
      label: 'Find page',
      source: 'Notion',
      integration: true,
    );
    for (final (steps, summary, icon) in [
      (
        [_step(read), _step(read), _step(_command), _step(_command)],
        'Read 1 file and ran 2 commands',
        LucideIcons.hammer,
      ),
      (
        [
          _step(read),
          _step(_command),
          _step(_edits('a.dart')),
          _step(_use(BridgeToolAction.webSearch, label: 'x')),
        ],
        'Ran 1 command, changed 1 file, and performed 2 other actions',
        LucideIcons.hammer,
      ),
      (
        [_step(_t3('create_issue')), _step(_t3('create_issue'))],
        'Filed 2 issues',
        LucideIcons.hammer,
      ),
      (
        [_step(_t3('create_issue'), failed: true), _step(read, failed: true)],
        'Tried to file an issue and read 1 file',
        LucideIcons.hammer,
      ),
      (
        [_step(docs), _step(_command)],
        'Used Notion integration and ran 1 command',
        LucideIcons.hammer,
      ),
      ([_step(read), _step(read)], 'Read 1 file', LucideIcons.eye),
    ]) {
      await show(tester, steps);
      expectOne(find.text(summary));
      expectOne(find.descendant(of: _group, matching: find.byIcon(icon)));
    }
    await show(
      tester,
      const [],
      before: [thought(41, 'One'), thought(42, 'B')],
    );
    expectOne(find.text('Thought (×2)'));
  });

  testWidgets('while the agent works, the newest group shows its latest step '
      'under its latest thought, and then its summary', (tester) async {
    final chat = await show(
      tester,
      [_step(_edits('a.dart'))],
      running: true,
      before: [thought(41, '**Planning the tests**\n\nFirst the login.')],
    );
    expectOne(find.text('Planning the tests'));
    await chat.emit(
      BridgeEventKind.itemStarted,
      turn: 1,
      item: _step(_command, id: 90, ended: false),
    );
    expectOne(find.text('Running npm'));
    expectOne(find.byIcon(LucideIcons.loader));
    expectNone(find.text('Thinking'));
    await tap(tester, _group);
    expectOne(find.bySemanticsLabel('Tool calls'));
    expectNone(find.text('Planning the tests'));
    await tap(tester, _group);

    await chat.emit(
      BridgeEventKind.itemCompleted,
      turn: 1,
      item: _step(_command, id: 90, failed: true),
    );
    expectNone(find.text('Failed npm'));
    expectOne(find.text('Thinking'));

    await chat.setTurns([turnOf(1)]);
    await chat.emit(
      BridgeEventKind.itemStarted,
      turn: 1,
      item: item(95, BridgeItemKind.assistantMessage),
    );
    expectNone(find.text('Thinking'));
  });

  testWidgets('a running turn without a step yet says Thinking, but not while '
      'it waits for an answer or writes its reply', (tester) async {
    final chat = await show(tester, const [], running: true);
    expectOne(find.text('Thinking'));
    await chat.emit(
      BridgeEventKind.itemStarted,
      turn: 1,
      item: item(95, BridgeItemKind.assistantMessage),
    );
    expectNone(find.text('Thinking'));
    await show(tester, const [], running: true, requests: [approvalOf('a1')]);
    expectNone(find.text('Thinking'));
  });
}
