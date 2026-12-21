import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/approval_card.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/session/session_state.dart';

import 'card_automations_test.dart' show taskOf;
import 'card_lineage_test.dart' show lineageWith, rowOf;
import 'card_servers_test.dart' show serverOf;
import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _remote = 'remote';
const _note = 'Make this larger.';
final _chip = find.text(_note);

class _TwoHosts {
  _TwoHosts(this.chat, this.there);

  final ChatBench chat;
  final FakeAgentHost there;

  WidgetTester get tester => chat.tester;

  List<String> get here => chat.actions;

  List<String> get elsewhere => ChatBench.actionsOf(there.session);

  Future<void> cross() =>
      chat.state.openThread('thread-1', address: _remote, root: acmeRoot);

  Future<void> back() async {
    await chat.state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
  }

  Future<void> releaseAcross(Finder button) async {
    final press = await tester.startGesture(tester.getCenter(button));
    await tester.pump();
    await cross();
    await press.up();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }
}

Future<_TwoHosts> _show(
  WidgetTester tester, [
  void Function(FakeSession session, String place)? fill,
]) async {
  final there = FakeAgentHost()
    ..environment = 'env-remote'
    ..threadList = [threadOf('thread-1', title: 'Remote work')];
  fill?.call(there.session, 'there');
  final chat = await showChat(
    tester,
    threads: [threadOf('thread-1', title: 'Fix login')],
    prepare: (host) => fill?.call(host.session, 'here'),
  );
  await chat.state.addHost(_remote, there);
  await tester.pumpAndSettle();
  return _TwoHosts(chat, there);
}

void main() {
  setUp(readPlainMarkdown);

  void Function(FakeSession, String) asking(
    BridgeRequest Function(String place) request,
  ) =>
      (session, place) => session
        ..current = snapshotOf(
          transcript: [userMessage(1, 'Run the build')],
          turns: [runningTurn(1), queuedTurn(2, 'Queued $place')],
          requests: [request(place)],
        )
        ..turnList = [runningTurn(1), queuedTurn(2, 'Queued $place')];

  void busy(FakeSession session, String place) => session
    ..current = snapshotOf(
      transcript: [userMessage(1, 'Run the build')],
      turns: [runningTurn(1), queuedTurn(2, 'Queued $place')],
    )
    ..turnList = [runningTurn(1), queuedTurn(2, 'Queued $place')];

  void working(FakeSession session, String place) => session
    ..automationList = [taskOf()]
    ..serverList = [serverOf(3000)]
    ..family = lineageWith(
      [
        rowOf(
          'main',
          title: 'Main',
          relation: BridgeLineageRelation.parentThread,
          group: BridgeLineageGroup.related,
          mergeTarget: true,
        ),
        rowOf('sub-1', title: 'Scout', stopSubagent: 'sub-1'),
      ],
      running: 1,
      mergeTargetTitle: 'Main',
      mergeReady: true,
      canMerge: true,
      canDisconnect: true,
    );

  final question = asking(
    (place) => questionsOf('r1', [
      questionOf('scope', 'Which scope $place?', options: ['Small']),
    ]),
  );

  for (final (name, fill, button) in [
    (
      'an approval',
      asking((place) => approvalOf('r1', prompt: 'rm $place')),
      find.text('Approve'),
    ),
    ('an answer', question, find.text('Small')),
    ('a dismissed question', question, find.byTooltip('Close')),
    ('Stop', busy, find.byType(StopButton)),
    ('Send now', busy, find.text('Send now')),
    ('Remove from queue', busy, find.byTooltip('Remove from queue')),
    ('Run now', working, find.byTooltip('Run now')),
    ('a paused task', working, find.byType(Switch)),
    ('Stop server', working, find.byTooltip('Stop server')),
    ('Stop subagent', working, find.byTooltip('Stop subagent')),
    (
      'Merge back',
      working,
      find.byTooltip('Merge this conversation back into Main'),
    ),
  ]) {
    testWidgets('$name pressed for a thread never reaches the thread with the '
        'same ids on another host', (tester) async {
      final hosts = await _show(tester, fill);
      await tester.pump(const Duration(milliseconds: 500));
      await hosts.releaseAcross(button);
      expect(hosts.elsewhere, isEmpty);
      expect(hosts.here, isEmpty);
    });
  }

  testWidgets('the other host’s approval still waits after the press meant for '
      'the first, and answers on its own', (tester) async {
    final hosts = await _show(
      tester,
      asking((place) => approvalOf('r1', prompt: 'rm $place')),
    );
    await hosts.releaseAcross(find.text('Decline'));
    expectOne(
      find.descendant(
        of: find.byType(ApprovalRow),
        matching: find.text('rm there'),
      ),
    );
    await tap(tester, find.text('Decline'));
    expect(hosts.elsewhere, ['respond r1 decline']);
  });

  testWidgets('an answer to a request that ended in the meantime is not sent', (
    tester,
  ) async {
    final chat = await showChat(tester, requests: [approvalOf('a1')]);
    final press = await tester.startGesture(
      tester.getCenter(find.text('Approve')),
    );
    chat.session.emit(
      event(BridgeEventKind.requestResolved, 1, requestId: 'a1'),
    );
    await tester.idle();
    await press.up();
    await tester.pumpAndSettle();
    expect(chat.actions, isEmpty);
  });

  testWidgets('a revert confirmed after another host’s thread opened reverts '
      'neither', (tester) async {
    final hosts = await _show(
      tester,
      (session, place) => session
        ..current = snapshotOf(
          transcript: [userMessage(1, 'Run the build')],
          turns: [turnOf(1)],
        )
        ..turnList = [turnOf(1)],
    );
    await hosts.chat.hover(find.text('Run the build'));
    await tap(tester, find.text('Edit from here'));
    await hosts.cross();
    await tester.pumpAndSettle();
    await tap(tester, find.text('Revert and keep changes'));
    expect(hosts.elsewhere, isEmpty);
    expect(hosts.here, isEmpty);
  });

  testWidgets('the sidebar lists the threads of the same id on both hosts, and '
      'an agent takes only its own thread out of the list', (tester) async {
    final hosts = await _show(tester);
    expectOne(find.text('Remote work'));
    hosts.there.agentList = [agentOf('news-bot', thread: 'thread-1')];
    await hosts.chat.state.agents.load();
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('session-thread-1')));
    expectNone(find.text('Remote work'));
  });

  testWidgets('an agent change applied for one host never reaches the agent '
      'with the same id on another', (tester) async {
    void agent(FakeSession session, String place) =>
        session.current = snapshotOf(
          transcript: [userMessage(1, 'Read our feeds.'), reply(1, 'Done.')],
          turns: [turnOf(1)],
        );
    final hosts = await _show(tester, agent);
    for (final host in [hosts.chat.host, hosts.there]) {
      host
        ..agentList = [agentOf('news-bot', thread: 'thread-1')]
        ..changeList = const [
          BridgeAgentChange(
            id: 5,
            kind: BridgeAgentChangeKind.instructions,
            thread: 'thread-1',
            turn: 1,
            before: '# a\n',
            after: '# b\n',
            held: true,
            undone: false,
          ),
        ];
    }
    await hosts.chat.state.agents.load();
    await hosts.cross();
    await hosts.back();
    await hosts.releaseAcross(find.byKey(const Key('change-5-Apply')));
    expect(hosts.there.calls, isNot(contains(startsWith('agent apply'))));
  });

  group('confirmed after the same thread id opened on another host,', () {
    const pullRequest = BridgeBranchPullRequest(
      number: 7,
      title: 'Add a feature',
      url: 'https://github.com/o/r/pull/7',
      state: 'open',
      draft: false,
      base: 'main',
    );
    BridgeGitStatus onFeature({
      List<BridgeFileChange> changes = const [],
      BridgeBranchPullRequest? pullRequest,
    }) => gitStatusOf(
      branch: 'feature',
      defaultBranch: false,
      changes: changes,
      pullRequest: pullRequest,
    );

    void Function(FakeSession, String) checkout(
      BridgeGitStatus status, {
      BridgePullRequestDetail? detail,
    }) =>
        (session, place) => session.gitBackend = FakeGit(status: status)
          ..detail = detail
          ..refList = [
            refOf('main', isDefault: true),
            refOf('feature', current: true),
          ];

    Future<void> openRefs(_TwoHosts hosts, [String query = '']) async {
      await tap(hosts.tester, find.byKey(const Key('branch-chevron')));
      await hosts.tester.enterText(
        find.byKey(const Key('branch-search')),
        query,
      );
      await hosts.tester.pumpAndSettle();
    }

    for (final (name, fill, open, confirm) in [
      (
        'Publish repository',
        checkout(gitStatusOf(remote: false, upstream: false)),
        (_TwoHosts hosts) async {
          await tap(hosts.tester, find.text('Publish repository'));
          await hosts.tester.enterText(
            find.byType(TextField).last,
            'owner/repo',
          );
          await hosts.tester.pumpAndSettle();
        },
        find.text('Publish'),
      ),
      ('a ref switch', checkout(onFeature()), openRefs, find.text('main')),
      (
        'a new ref',
        checkout(onFeature()),
        (_TwoHosts hosts) => openRefs(hosts, 'new'),
        find.text('Create new ref “new”'),
      ),
      (
        'a ref switch that carries changes',
        checkout(onFeature(changes: [fileOf('a.dart')])),
        (_TwoHosts hosts) async {
          await openRefs(hosts);
          await tap(hosts.tester, find.text('main'));
        },
        find.text('Switch branch'),
      ),
      for (final place in ['Local', 'Worktree'])
        (
          'a pull request checkout ($place)',
          checkout(onFeature()),
          (_TwoHosts hosts) async {
            await openRefs(hosts, '42');
            await tap(hosts.tester, find.text('Checkout pull request'));
            await hosts.tester.pump(const Duration(milliseconds: 450));
            await hosts.tester.pumpAndSettle();
          },
          find.text(place),
        ),
      (
        'Push to main',
        checkout(gitStatusOf(ahead: 1)),
        (_TwoHosts hosts) => tap(hosts.tester, find.text('Push')),
        find.text('Push to main'),
      ),
      (
        'Commit',
        checkout(onFeature(changes: [fileOf('a.dart')])),
        (_TwoHosts hosts) async {
          await tap(hosts.tester, find.byTooltip('Git action options'));
          await tap(hosts.tester, find.text('Commit'));
        },
        find.widgetWithText(PrimaryButton, 'Commit'),
      ),
      (
        'Merge',
        checkout(
          onFeature(pullRequest: pullRequest),
          detail: pullRequestDetailOf(action: 'merge'),
        ),
        (_TwoHosts hosts) => tap(hosts.tester, find.text('Merge…')),
        find.widgetWithText(PrimaryButton, 'Merge'),
      ),
      (
        'Delete branch',
        checkout(
          onFeature(pullRequest: pullRequest),
          detail: pullRequestDetailOf(
            state: 'merged',
            actions: const ['delete-branch'],
          ),
        ),
        (_TwoHosts hosts) async {
          await hosts.chat.openPanel('Pull request');
          await tap(hosts.tester, find.byKey(const Key('pull request menu')));
          await tap(hosts.tester, find.text('Delete branch'));
        },
        find.widgetWithText(DangerButton, 'Delete branch'),
      ),
    ]) {
      testWidgets('$name never reaches the other thread', (tester) async {
        final hosts = await _show(tester, fill);
        await open(hosts);
        final remote = hosts.there.session.gitBackend;
        await hosts.cross();
        await tester.pumpAndSettle();
        remote.calls.clear();
        await tap(tester, confirm);
        expect(remote.calls, isEmpty);
        expect(hosts.elsewhere, isEmpty);
        await tester.pump(const Duration(seconds: 10));
      });
    }

    for (final (name, loaded) in [
      ('already loaded', true),
      ('still loading', false),
    ]) {
      testWidgets(
        'an armed merge is not armed for the same pull request there, '
        '$name',
        (tester) async {
          final hosts = await _show(
            tester,
            checkout(
              onFeature(pullRequest: pullRequest),
              detail: pullRequestDetailOf(actions: const ['merge']),
            ),
          );
          await hosts.chat.openPanel('Pull request');
          await tap(tester, find.text('Squash and merge'));
          expectOne(find.text('Confirm merge?'));
          final remote = hosts.there.session.gitBackend;
          final loading = Completer<void>();
          if (!loaded) remote.gates['pullRequest'] = loading;
          await hosts.cross();
          for (var step = 0; step < 5; step++) {
            await tester.idle();
          }
          await tester.pump();
          loading.complete();
          await tester.pumpAndSettle();
          expectNone(find.text('Confirm merge?'));
          await tap(tester, find.text('Squash and merge'));
          for (final git in [remote, hosts.chat.git]) {
            expect(git.calls, isNot(contains(startsWith('pr '))));
          }
        },
      );
    }
  });

  group('a Browser annotation', () {
    testWidgets('and its screenshot of a send that fails after the switch '
        'return to their own host only', (tester) async {
      final hosts = await _show(tester);
      final chat = hosts.chat;
      await chat.attachPick(_note);
      final sending = chat.session.gates['send'] = Completer<void>();
      chat.session.sendError = StateError('offline');
      await chat.submit('Fix this page');

      await hosts.cross();
      await tester.pumpAndSettle();
      sending.complete();
      await tester.pumpAndSettle();
      expectNone(_chip);
      expect(chat.draft.text, isEmpty);
      await chat.submit('Unrelated');
      expect(hosts.elsewhere, ['send Unrelated']);
      expect(hosts.there.session.previewAnnotations, isEmpty);
      expect(hosts.there.calls, isNot(contains(startsWith('upload '))));

      chat.session.sendError = null;
      await hosts.back();
      expectOne(_chip);
      expect(chat.draft.text, 'Fix this page');
      await chat.submit();
      expect(chat.session.previewAnnotations.single.comment, _note);
      expect(chat.host.calls, contains(startsWith('upload ')));
      expect(hosts.there.calls, isNot(contains(startsWith('upload '))));
    });

    testWidgets('waits through the archive and delete of the thread with the '
        'same id on the other host', (tester) async {
      final hosts = await _show(tester);
      final chat = hosts.chat;
      await chat.attachPick(_note);
      await hosts.cross();
      await tester.pumpAndSettle();
      expectNone(_chip);
      await hosts.back();
      for (final end in [
        () => chat.state.archive(
          'thread-1',
          address: _remote,
          root: acmeRoot,
          archived: true,
        ),
        () => chat.state.delete(
          'thread-1',
          address: _remote,
          root: acmeRoot,
          worktree: false,
        ),
      ]) {
        expect(await end(), isTrue);
        await tester.pumpAndSettle();
        expectOne(_chip);
        expect([for (final e in chat.engines) e.disposed], [false, true]);
      }
    });

    testWidgets('attached as the other host’s thread opens stays with the page '
        'it was drawn on', (tester) async {
      final hosts = await _show(tester);
      final chat = hosts.chat;
      await chat.pickElement(_note);
      final shot = chat.engines.single.snapshotGate = Completer<void>();
      await tester.tap(find.byKey(const Key('browser annotation attach')));
      await tester.pump();
      await hosts.cross();
      shot.complete();
      await tester.pumpAndSettle();
      expectNone(_chip);
      await chat.submit('Unrelated');
      expect(hosts.there.session.previewAnnotations, isEmpty);
    });
  });

  testWidgets('the Browser page of a thread stays on its host, floating too', (
    tester,
  ) async {
    final hosts = await _show(tester);
    final chat = hosts.chat;
    await chat.openPanel('Browser');
    await chat.browseTo('example.com');
    chat.engines.single.navigated(
      BrowserStatus(url: Uri.parse('https://example.com')),
    );
    await tester.pump();
    await hosts.cross();
    await tester.pumpAndSettle();
    expect(chat.addressText, isEmpty);
    await hosts.back();
    expect(chat.addressText, 'https://example.com');

    final player = find.byKey(const Key('browser mini player'));
    await tap(tester, find.byTooltip('Float preview over chat'));
    expectOne(player);
    await hosts.cross();
    await tester.pumpAndSettle();
    expectNone(player);
    await hosts.back();
    expectOne(player);
  });

  testWidgets('a server browser tab with the same id on another host shows and '
      'steers that host’s page', (tester) async {
    final hosts = await _show(
      tester,
      (session, place) => session.browserTabList = [
        browserTabOf('t1', title: 'App', url: 'http://$place:3000/'),
      ],
    );
    final chat = hosts.chat;
    await chat.openPanel('Browser');
    await tap(tester, find.text('App'));
    expect(hosts.here, contains(startsWith('browser view t1')));
    await hosts.cross();
    await tester.pumpAndSettle();
    expect(hosts.elsewhere, contains(startsWith('browser view t1')));
  });
}
