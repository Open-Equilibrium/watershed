import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/device_views.dart';
import 'package:liquid/src/workspace/messages_place.dart';
import 'package:liquid/src/workspace/repository_list.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';

Future<void> mountMessagesList(
  WidgetTester tester,
  SessionState state,
  DeviceViews views, {
  MessagesLists? memory,
  WorkspaceState? workspace,
  VoidCallback? onAddProject,
  Size size = const Size(800, 900),
}) => pumpApp(
  tester,
  Scaffold(
    body: RepositoryListPage(
      place: () => MessagesPlace(
        memory: memory ?? MessagesLists(),
        device: views,
        session: state,
        workspace: workspace,
        onAddProject: onAddProject,
      ),
      onClose: () {},
    ),
  ),
  size: size,
);

Future<void> pickIn(WidgetTester tester, String menu, List<String> path) async {
  await tap(tester, find.byKey(Key(menu)));
  for (final label in path) {
    await tap(tester, inside(find.byType(Menu), find.text(label)).last);
  }
}

Future<void> closeMenu(WidgetTester tester) async {
  while (find.byType(Menu).evaluate().isNotEmpty) {
    await key(tester, .escape);
  }
}

List<String> shownRows(
  WidgetTester tester,
  List<PullRequestSummary> pulls,
) {
  double top(PullRequestSummary pull) =>
      tester.getTopLeft(find.text(pull.title)).dy;
  final shown = [
    for (final pull in pulls)
      if (find.text(pull.title).evaluate().isNotEmpty) pull,
  ]..sort((a, b) => top(a).compareTo(top(b)));
  return [for (final pull in shown) pull.title];
}
