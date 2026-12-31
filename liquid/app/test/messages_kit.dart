import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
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

Finder inMenu(String label) => inside(find.byType(Menu), find.text(label)).last;

Future<void> pickIn(WidgetTester tester, String menu, List<String> path) async {
  await tap(tester, find.byKey(Key(menu)));
  for (final label in path) {
    await tap(tester, inMenu(label));
  }
}

Future<void> closeMenu(WidgetTester tester) async {
  while (find.byType(Menu).evaluate().isNotEmpty) {
    await key(tester, .escape);
  }
}
