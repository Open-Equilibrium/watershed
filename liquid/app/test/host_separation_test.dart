import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agent_chat.dart';
import 'package:liquid/src/agent/approval_card.dart';
import 'package:liquid/src/agent/card_lineage.dart';
import 'package:liquid/src/agent/threads_section.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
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

class _TwoHosts(final ChatBench chat, final FakeAgentHost there) {
  WidgetTester get tester => chat.tester;

  List<String> get here => chat.actions;

  List<String> get elsewhere => ChatBench.actionsOf(there.session);

  Future<void> cross() =>
      chat.state.openThread('thread-1', address: _remote, root: acmeRoot);

  Future<void> back() async {
    await chat.state.openThread('thread-1', root: acmeRoot);
    await tester.pumpAndSettle();
  }

  Future<void> releaseAcross(
    Finder button, {
    Future<void> Function()? move,
    bool repainted = false,
  }) async {
    final press = await tester.startGesture(tester.getCenter(button));
    await tester.pump();
    await (move ?? cross)();
    if (repainted) await tester.pumpAndSettle();
    await press.up();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }
}

typedef _Fill = void Function(FakeAgentHost host, String place);

class const _Action(
  final String name,
  final _Fill fill,
  final String sent,
  final Finder button, {
  final Future<void> Function(ChatBench chat)? open,
  final bool inThread = true,
}) {
  Future<void> show(ChatBench chat) async {
    await chat.tester.pumpAndSettle();
    await chat.tester.pump(const Duration(milliseconds: 500));
    await open?.call(chat);
  }

  int reached(FakeAgentHost host) => [
    ...host.calls,
    ...host.session.calls,
    ...host.session.gitBackend.calls,
  ].where((call) => call == sent).length;
}

FakeAgentHost _hostWith(_Fill? fill, String place, {String? environment}) {
  final host = FakeAgentHost()
    ..environment = environment ?? 'env-$place'
    ..onlyInWorktree = true
    ..threadList = [
      threadOf('thread-1', title: 'Work $place', worktree: '/work/tree'),
    ];
  fill?.call(host, place);
  return host;
}

HostThread _listed(ChatBench chat) =>
    chat.state.listedThread('thread-1', chat.state.hostOf(null))!;

Future<_TwoHosts> _show(WidgetTester tester, [_Fill? fill]) async {
  final there = _hostWith(fill, _remote);
  final chat = await showChat(
    tester,
    threads: [threadOf('thread-1', title: 'Work here', worktree: '/work/tree')],
    prepare: (host) {
      host.onlyInWorktree = true;
      fill?.call(host, 'here');
    },
  );
  await chat.state.addHost(_remote, there);
  await tester.pumpAndSettle();
  return _TwoHosts(chat, there);
}

void main() {
  setUp(readPlainMarkdown);

  _Fill asking(BridgeRequest Function(String place) request) =>
      (host, place) => host.session.current = snapshotOf(
        transcript: [userMessage(1, 'Run the build')],
        turns: host.session.turnList = [runningTurn(1)],
        requests: [request(place)],
      );

  void busy(FakeAgentHost host, String place) =>
      host.session.current = snapshotOf(
        transcript: [userMessage(1, 'Run the build')],
        turns: host.session.turnList = [
          runningTurn(1),
          queuedTurn(2, 'Queued $place'),
        ],
      );

  void done(FakeAgentHost host, String place) =>
      host.session.current = snapshotOf(
        transcript: [userMessage(1, 'Run the build')],
        turns: host.session.turnList = [turnOf(1)],
      );

  void hosting(FakeAgentHost host, String place) {
    host
      ..agentList = [agentOf('news-bot', thread: 'thread-1')]
      ..changeList = const [
        BridgeAgentChange(
          id: 5,
          kind: .instructions,
          thread: 'thread-1',
          turn: 1,
          before: '# a\n',
          after: '# b\n',
          held: true,
          undone: false,
        ),
      ];
    done(host, place);
  }

  void mentioning(FakeAgentHost host, String place) {
    host
      ..agentList = [agentOf('scout', thread: 'thread-scout')]
      ..mentionList = [
        BridgeMention(
          agent: 'agent-scout',
          name: 'scout',
          title: 'Scout',
          icon: '',
          thread: 'thread-scout',
          message: 'msg-1',
          text: 'is main green?',
          createdMs: 2000,
          answered: true,
          answer: 'Yes $place.',
        ),
      ];
    done(host, place);
  }

  void working(FakeAgentHost host, String place) {
    host.threadList = [...host.threadList, threadOf('sub-1', title: 'Helper')];
    host.session
      ..automationList = [taskOf()]
      ..serverList = [serverOf(3000)]
      ..family = lineageWith(
        [
          rowOf(
            'main',
            title: 'Main',
            relation: .parentThread,
            group: .related,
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
  }

  final question = asking(
    (place) => questionsOf('r1', [
      questionOf('scope', 'Which scope $place?', options: ['Small']),
    ]),
  );

  const pullRequest = BranchPullRequest(
    number: 7,
    title: 'Add a feature',
    url: 'https://github.com/o/r/pull/7',
    state: 'open',
    draft: false,
    base: 'main',
  );
  BridgeGitStatus onFeature({
    List<BridgeFileChange> changes = const [],
    BranchPullRequest? pullRequest,
  }) => gitStatusOf(
    branch: 'feature',
    defaultBranch: false,
    changes: changes,
    pullRequest: pullRequest,
  );

  _Fill checkout(
    BridgeGitStatus status, {
    BridgePullRequestDetail? detail,
    List<BridgeRef> refs = const [],
  }) =>
      (host, place) => host.session.gitBackend = FakeGit(status: status)
        ..detail = detail
        ..refList = [
          refOf('main', isDefault: true),
          refOf('feature', current: true),
          ...refs,
        ];

  Future<void> openRefs(ChatBench chat, [String query = '']) async {
    await tap(chat.tester, find.byKey(const Key('branch-chevron')));
    await chat.tester.enterText(find.byKey(const Key('branch-search')), query);
    await chat.tester.pumpAndSettle();
  }

  for (final action in [
    _Action(
      'an approval',
      asking((place) => approvalOf('r1', prompt: 'rm $place')),
      'respond r1 accept',
      find.text('Approve'),
    ),
    _Action('an answer', question, 'answer r1 scope=Small', find.text('Small')),
    _Action(
      'a dismissed question',
      question,
      'dismiss r1',
      find.byTooltip('Close'),
    ),
    _Action('Stop', busy, 'stop', find.byType(StopButton)),
    _Action(
      'a steering message',
      busy,
      'steer Go on',
      find.byType(SendButton),
      open: (chat) => chat.type('Go on'),
    ),
    _Action('Send now', busy, 'send now 2', find.text('Send now')),
    _Action(
      'Remove from queue',
      busy,
      'cancel 2',
      find.byTooltip('Remove from queue'),
    ),
    _Action(
      'a revert',
      done,
      'revert 1 files=false',
      find.text('Revert and keep changes'),
      open: (chat) async {
        final mouse = await chat.tester.createGesture(kind: .mouse);
        await mouse.addPointer(
          location: chat.tester.getCenter(find.text('Run the build')),
        );
        await chat.tester.pumpAndSettle();
        await tap(chat.tester, find.byTooltip('Edit from here'));
        await mouse.removePointer();
      },
    ),
    _Action(
      'a deletion with its worktree',
      done,
      'delete thread-1 worktree=true',
      find.text('Delete thread'),
      open: (chat) async {
        await tap(
          chat.tester,
          find.descendant(
            of: find.byType(ThreadsSection),
            matching: find.text('Work ${chat.state.thread.address ?? 'here'}'),
          ),
          buttons: kSecondaryButton,
        );
        await tap(chat.tester, find.text('Delete…'));
        await tap(chat.tester, find.text('Also delete the worktree'));
      },
      inThread: false,
    ),
    _Action(
      'the agent’s Permissions',
      hosting,
      'agent update agent-news-bot rename=null model=null permissions=fullAccess',
      find.text('Full access').last,
      open: (chat) => tap(chat.tester, find.text('Permissions')),
    ),
    _Action(
      'the agent’s Instructions',
      hosting,
      'agent instructions agent-news-bot',
      find.text('Save'),
      open: (chat) async {
        await tap(chat.tester, find.text('Instructions'));
        await chat.tester.enterText(find.byType(TextField).last, '# news');
        await chat.tester.pumpAndSettle();
      },
    ),
    _Action(
      'an applied agent change',
      hosting,
      'agent apply agent-news-bot 5',
      find.byKey(const Key('change-5-Apply')),
    ),
    _Action('Run now', working, 'run automation a1', find.byTooltip('Run now')),
    _Action(
      'a paused task',
      working,
      'automation a1 enabled=false',
      find.byType(Switch),
    ),
    _Action(
      'Stop server',
      working,
      'stop server 4242 3000',
      find.byTooltip('Stop server'),
    ),
    _Action(
      'Stop subagent',
      working,
      'stop subagent sub-1',
      find.byTooltip('Stop subagent'),
    ),
    _Action(
      'Merge back',
      working,
      'merge back',
      find.byTooltip('Merge this conversation back into Main'),
    ),
    _Action(
      'a related thread',
      working,
      'open sub-1',
      find.descendant(
        of: find.byType(LineageSection),
        matching: find.text('Scout'),
      ),
    ),
    _Action(
      'a mentioned agent',
      mentioning,
      'open thread-scout',
      find.descendant(
        of: find.byType(MentionBlock),
        matching: find.text('Open'),
      ),
    ),
    _Action(
      'Publish repository',
      checkout(gitStatusOf(remote: false, upstream: false)),
      'publish github owner/repo public=false',
      find.text('Publish'),
      open: (chat) async {
        await tap(chat.tester, find.text('Publish repository'));
        await chat.tester.enterText(find.byType(TextField).last, 'owner/repo');
        await chat.tester.pumpAndSettle();
      },
    ),
    _Action(
      'a ref switch',
      checkout(onFeature()),
      'switch main',
      find.text('main'),
      open: openRefs,
    ),
    _Action(
      'a switch to a ref in another worktree',
      checkout(onFeature(), refs: [refOf('docs', worktree: '/work/docs')]),
      'branch docs worktree=/work/docs',
      find.text('docs'),
      open: openRefs,
    ),
    _Action(
      'a new ref',
      checkout(onFeature()),
      'create new',
      find.text('Create new ref “new”'),
      open: (chat) => openRefs(chat, 'new'),
    ),
    _Action(
      'a ref switch that carries changes',
      checkout(onFeature(changes: [fileOf('a.dart')])),
      'switch main',
      find.text('Switch branch'),
      open: (chat) async {
        await openRefs(chat);
        await tap(chat.tester, find.text('main'));
      },
    ),
    for (final (place, worktree) in [('Local', false), ('Worktree', true)])
      _Action(
        'a pull request checkout ($place)',
        checkout(onFeature()),
        'check out 42 worktree=$worktree',
        find.text(place),
        open: (chat) async {
          await openRefs(chat, '42');
          await tap(chat.tester, find.text('Checkout pull request'));
          await chat.tester.pump(const Duration(milliseconds: 450));
          await chat.tester.pumpAndSettle();
        },
      ),
    _Action(
      'a pull',
      checkout(gitStatusOf(behind: 1)),
      'pull',
      find.text('Pull'),
    ),
    _Action(
      'Push to main',
      checkout(gitStatusOf(ahead: 1)),
      'run commitPush message=null files=null feature=false',
      find.text('Push to main'),
      open: (chat) => tap(chat.tester, find.text('Push')),
    ),
    _Action(
      'Commit',
      checkout(onFeature(changes: [fileOf('a.dart')])),
      'run commit message=null files=null feature=false',
      find.widgetWithText(PrimaryButton, 'Commit'),
      open: (chat) async {
        await tap(chat.tester, find.byTooltip('Git action options'));
        await tap(chat.tester, find.text('Commit'));
      },
    ),
    _Action(
      'Merge',
      checkout(
        onFeature(pullRequest: pullRequest),
        detail: pullRequestDetailOf(action: 'merge'),
      ),
      'pr 7 merge merge=squash head=abc1234',
      find.widgetWithText(PrimaryButton, 'Merge'),
      open: (chat) => tap(chat.tester, find.text('Merge…')),
    ),
    _Action(
      'a merge armed in the panel',
      checkout(
        onFeature(pullRequest: pullRequest),
        detail: pullRequestDetailOf(actions: const ['merge']),
      ),
      'pr 7 merge merge=squash head=abc1234',
      find.text('Confirm merge?'),
      open: (chat) async {
        await chat.openPanel('Pull request');
        await tap(chat.tester, find.text('Squash and merge'));
      },
    ),
    _Action(
      'Delete branch',
      checkout(
        onFeature(pullRequest: pullRequest),
        detail: pullRequestDetailOf(
          state: 'merged',
          actions: const ['delete-branch'],
        ),
      ),
      'pr 7 delete-branch merge=null',
      find.widgetWithText(DangerButton, 'Delete branch'),
      open: (chat) async {
        await chat.openPanel('Pull request');
        await tap(chat.tester, find.byKey(const Key('pull request menu')));
        await tap(chat.tester, find.text('Delete branch'));
      },
    ),
    _Action(
      'a pull request comment',
      checkout(onFeature(pullRequest: pullRequest)),
      'pr 7 comment Fine',
      find.text('Send'),
      open: (chat) async {
        await chat.openPanel('Pull request');
        await chat.tester.enterText(
          find.byKey(const Key('pull request composer')),
          'Fine',
        );
        await chat.tester.pumpAndSettle();
      },
    ),
  ]) {
    testWidgets('${action.name} never reaches a thread or agent host other '
        'than the one it was shown for, and works again after a reconnect', (
      tester,
    ) async {
      Future<(ChatBench, FakeAgentHost)> show() async {
        final hosts = await _show(tester, action.fill);
        await hosts.cross();
        await action.show(hosts.chat);
        return (hosts.chat, hosts.there);
      }

      for (final repainted in [false, true]) {
        final (chat, _) = await show();
        await _TwoHosts(chat, chat.host).releaseAcross(
          action.button,
          move: () => chat.state.openThread('thread-1', root: acmeRoot),
          repainted: repainted,
        );
        expect(action.reached(chat.host), 0, reason: 'switched before');
        if (action.inThread) expectNone(find.byType(Dialog));
      }

      final hosts = await _show(tester, action.fill);
      final _TwoHosts(chat: switched, :there) = hosts;
      await action.show(switched);
      await hosts.releaseAcross(action.button);
      expect(switched.state.thread.session, same(there.session));
      expect(action.reached(there), 0, reason: 'switched to remote');
      if (!action.inThread) await key(tester, .escape);
      expectNone(find.byType(Dialog));

      await action.show(switched);
      await tester.tap(action.button);
      await switched.state.openThread('thread-1', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(action.reached(switched.host), 0, reason: 'switched after');
      expect(action.reached(there), lessThan(2));

      for (final (same, repainted) in [
        (false, false),
        (false, true),
        (true, false),
        (true, true),
      ]) {
        final (chat, before) = await show();
        final next = _hostWith(
          action.fill,
          _remote,
          environment: same ? before.environment : 'env-other',
        );
        await _TwoHosts(chat, before).releaseAcross(
          action.button,
          move: () => chat.state.addHost(_remote, next),
          repainted: repainted,
        );
        if (find.byType(Dialog).evaluate().isNotEmpty) {
          await tap(tester, action.button);
        }
        expect(action.reached(next), 0, reason: 'replaced, same: $same');
        if (!same) {
          expect(chat.state.thread.session, isNull);
          expect(chat.state.thread.openFailed.value, isTrue);
          continue;
        }
        await action.show(chat);
        await tap(tester, action.button);
        await tester.pump(const Duration(milliseconds: 500));
        expect(action.reached(next), 1, reason: 'reconnected');
      }
      await tester.pump(const Duration(seconds: 10));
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
        matching: find.text('rm remote'),
      ),
    );
    await tap(tester, find.text('Decline'));
    expect(hosts.elsewhere, ['respond r1 decline']);
  });

  for (final (name, renew) in <(String, Future<void> Function(ChatBench))>[
    (
      'its agent host reconnected',
      (chat) => chat.state.addHost(
        null,
        FakeAgentHost(session: chat.session)..threadList = chat.host.threadList,
      ),
    ),
    ('it was opened again', (chat) => chat.state.openListed(_listed(chat))),
    (
      'it moved to another project',
      (chat) => chat.state.moveThread(_listed(chat), '/work/other'),
    ),
    (
      'opening it had failed and ⌘1 tried again',
      (chat) async {
        chat.host.openError = 'the host is busy';
        await chat.state.openListed(_listed(chat));
        chat.host.openError = null;
        await chat.tester.pump();
        await chat.press(.digit1);
      },
    ),
  ]) {
    testWidgets('a thread shows and answers what waits now once $name', (
      tester,
    ) async {
      final chat = await showChat(
        tester,
        threads: [threadOf('thread-1', title: 'Fix login')],
        size: const Size(2200, 900),
        requests: [approvalOf('r1', prompt: 'rm old')],
      );
      await chat.openPanel('Browser');
      final next = chat.host.session = FakeSession()
        ..sessionTitle = 'Fix sign-in'
        ..current = snapshotOf(requests: [approvalOf('r2', prompt: 'rm new')]);
      await renew(chat);
      await tester.pumpAndSettle();
      expectNone(find.text('rm old'));
      expectOne(find.text('rm new'));
      expectOne(chat.inHeader('Fix sign-in'));
      next.browserTabUpdates.add([
        browserTabOf('t1', title: 'App', url: 'http://localhost:3000/'),
      ]);
      await tester.pumpAndSettle();
      expectOne(find.text('App'));
      await tap(tester, find.text('Approve'));
      expect(next.calls, contains('respond r2 accept'));
    });
  }

  testWidgets('a dialog and a menu opened in a thread close with it', (
    tester,
  ) async {
    final hosts = await _show(tester, hosting);
    for (final (opener, buttons, shown) in [
      (find.text('Instructions'), kPrimaryButton, find.byType(Dialog)),
      (find.text('Rename'), kSecondaryButton, find.byType(Menu)),
    ]) {
      await tap(tester, opener, buttons: buttons);
      expectOne(shown);
      await hosts.cross();
      await tester.pumpAndSettle();
      expectNone(shown);
      await hosts.back();
    }
  });

  testWidgets('an answer to a request that ended in the meantime is not sent', (
    tester,
  ) async {
    final chat = await showChat(tester, requests: [approvalOf('a1')]);
    final press = await tester.startGesture(
      tester.getCenter(find.text('Approve')),
    );
    chat.session.emit(event(.requestResolved, 1, requestId: 'a1'));
    await tester.idle();
    await press.up();
    await tester.pumpAndSettle();
    expect(chat.actions, isEmpty);
  });

  testWidgets('the sidebar lists the threads of the same id on both hosts, and '
      'an agent takes only its own thread out of the list', (tester) async {
    final hosts = await _show(tester);
    expectOne(find.text('Work remote'));
    hosts.there.agentList = [agentOf('news-bot', thread: 'thread-1')];
    await hosts.chat.state.agents.load();
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('session-thread-1')));
    expectNone(find.text('Work remote'));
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
      await chat.openPanel('Browser');
      await hosts.back();
      final listed = chat.state.listedThread(
        'thread-1',
        chat.state.hostOf(_remote),
      )!;
      for (final end in [
        () => chat.state.archive(listed, archived: true),
        () => chat.state.delete(listed, worktree: false),
      ]) {
        expect(await end(), isTrue);
        await tester.pumpAndSettle();
        expectOne(_chip);
        expect([for (final e in chat.engines) e.disposed], [false, true]);
      }
    });

    for (final (name, end) in <(String, Future<bool> Function(ChatBench))>[
      ('archived', (chat) => chat.state.archive(_listed(chat), archived: true)),
      ('deleted', (chat) => chat.state.delete(_listed(chat), worktree: false)),
    ]) {
      testWidgets('is not put back by a send that fails once its thread was '
          '$name', (tester) async {
        final chat = (await _show(tester)).chat;
        await chat.attachPick(_note);
        final sending = chat.session.gates['send'] = Completer<void>();
        chat.session.sendError = StateError('offline');
        await chat.submit('Fix this page');
        expect(await end(chat), isTrue);
        sending.complete();
        await tester.pumpAndSettle();
        await chat.open('thread-1');
        expectNone(_chip);
        expect(chat.draft.text, name == 'deleted' ? isEmpty : 'Fix this page');
      });
    }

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
    await chat.openPanel('Browser');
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
      (host, place) => host.session.browserTabList = [
        browserTabOf('t1', title: 'App', url: 'http://$place:3000/'),
      ],
    );
    final chat = hosts.chat;
    await chat.openPanel('Browser');
    await tap(tester, find.text('App'));
    expect(hosts.here, contains(startsWith('browser view t1')));
    await hosts.cross();
    await tester.pumpAndSettle();
    await chat.openPanel('Browser');
    await tap(tester, find.text('App'));
    expect(hosts.elsewhere, contains(startsWith('browser view t1')));
  });
}
