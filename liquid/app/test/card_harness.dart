import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/turn_scope.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/system_open.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

FakeSession dirtySession() {
  final git = FakeGit(
    status: gitStatusOf(
      branch: 'feature',
      defaultBranch: false,
      changes: [
        fileOf('a.dart', added: 2),
        fileOf('b.dart', added: 1, removed: 1),
      ],
      workingAdded: 3,
      workingRemoved: 1,
      pullRequest: pullRequestOf(),
    ),
  );
  return FakeSession()..gitBackend = git;
}

Future<SessionState> pumpCard(
  WidgetTester tester, {
  required FakeSession session,
  List<BridgeAgent> agents = const [],
  SessionCardSettings settings = const SessionCardSettings(),
  SessionCardSettingsController? controller,
  double height = 600,
  bool beside = true,
  ValueChanged<DiffScope>? onChanges,
  VoidCallback? onOutsidePress,
  VoidCallback? onPullRequest,
  String? address,
  FakeAgentHost? computer,
  String root = acmeRoot,
  String? branch,
  List<LinkedPullRequest>? links,
  void Function(FakeAgentHost host)? prepare,
}) async {
  final project = FakeAgentHost(session: session)
    ..agentList = agents
    ..threadList = [
      threadOf(
        'thread-1',
        worktree: '/repo/.worktrees/fix-login',
        branch: branch,
        links: links,
      ),
    ];
  prepare?.call(project);
  final state = SessionState(
    address == null ? project : computer ?? FakeAgentHost(),
  );
  addTearDown(state.dispose);
  await tester.pump();
  if (address != null) await state.addHost(address, project);
  await state.loadStart();
  await state.openThread('thread-1', address: address, root: root);
  await pumpApp(
    tester,
    Material(
      child: Align(
        alignment: .topRight,
        child: SizedBox(
          width: 280,
          height: height,
          child: SessionCard(
            state: state,
            settings: controller ?? SessionCardSettingsController(settings),
            onChanges: onChanges ?? (_) {},
            onRunScript: (_) {},
            onPullRequest: onPullRequest ?? () {},
            beside: beside,
            onOutsidePress: onOutsidePress ?? () {},
          ),
        ),
      ),
    ),
  );
  return state;
}

String? Function() recordClipboard(WidgetTester tester) {
  String? copied;
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = (call.arguments as Map)['text'] as String?;
      }
      return null;
    },
  );
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    ),
  );
  return () => copied;
}

List<String> recordOpens() {
  final opened = <String>[];
  final original = runOpener;
  runOpener = (program, arguments) async {
    opened.add(arguments.single);
    return ProcessResult(0, 0, '', '');
  };
  addTearDown(() => runOpener = original);
  return opened;
}
