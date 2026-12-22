import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/sidebar_settings.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _button = find.byKey(const Key('thread-scope'));

Finder _inMenu(String text) => inside(find.byType(Menu), find.text(text));

void main() {
  Future<ChatBench> showProjects(WidgetTester tester) => showChat(
    tester,
    open: null,
    size: const Size(1200, 800),
    threads: [
      threadOf('one', title: 'Fix login'),
      threadOf('two', title: 'Build the page'),
      threadOf(
        'three',
        title: 'Plan the week',
        placement: placementOf(settled: true),
      ),
    ],
    prepare: (host) => host
      ..threadRoots = {'two': '/work/web', 'three': '/work/ops'}
      ..projectList = const [
        BridgeHostProject(root: '/work/new-app', title: 'new-app'),
      ],
  );

  Future<void> scope(WidgetTester tester, String choice) async {
    await tap(tester, _button);
    await tap(tester, _inMenu(choice));
  }

  void expectThreads(List<String> titles) {
    for (final title in ['Fix login', 'Build the page']) {
      expect(
        find.text(title),
        titles.contains(title) ? findsOneWidget : findsNothing,
      );
    }
  }

  testWidgets('the sidebar shows only the threads of the chosen projects', (
    tester,
  ) async {
    final bench = await showProjects(tester);
    await scope(tester, 'web');
    expectThreads(['Build the page']);
    expectOne(find.byTooltip('Projects: web'));

    await tap(tester, _button);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tap(tester, _inMenu('acme-api'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    expectThreads(['Fix login', 'Build the page']);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    await scope(tester, 'ops');
    expectOne(find.text('No active threads in ops'));
    await scope(tester, 'new-app');
    expectOne(find.text('No threads in new-app yet'));
    await tap(tester, find.text('Show all projects'));
    expectThreads(['Fix login', 'Build the page']);

    await scope(tester, 'web');
    await bench.state.openThread('one', root: acmeRoot);
    await tester.pumpAndSettle();
    expectThreads(['Fix login', 'Build the page']);
  });

  testWidgets('the project menu searches its projects by name', (tester) async {
    await showProjects(tester);
    await tap(tester, _button);
    await tester.enterText(find.byKey(const Key('thread-scope-search')), 'we');
    await tester.pumpAndSettle();
    expectNone(_inMenu('ops'));
    expectNone(find.text('All projects'));
    await tester.enterText(find.byKey(const Key('thread-scope-search')), 'zz');
    await tester.pumpAndSettle();
    expectOne(find.text('No matching projects.'));
  });

  testWidgets('with several agent hosts the sidebar can leave one out', (
    tester,
  ) async {
    final bench = await showProjects(tester);
    await tap(tester, _button);
    expectNone(find.text('All agent hosts'));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await bench.state.addHost(
      'build-box',
      FakeAgentHost()
        ..environment = 'env-box'
        ..hostName = 'Build box'
        ..threadList = [threadOf('far', title: 'Nightly build')],
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Nightly build'));

    await tap(tester, _button);
    await tap(tester, _inMenu('Build box').last);
    expect(find.text('Nightly build'), findsNothing);
    expectThreads(['Fix login', 'Build the page']);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectOne(find.byTooltip('Projects · This Mac'));

    await scope(tester, 'All agent hosts');
    expectOne(find.text('Nightly build'));
  });

  testWidgets('removing the last other agent host brings back the threads of '
      'a hidden This Mac', (tester) async {
    final bench = await showProjects(tester);
    final sidebar = bench.state.sidebar;
    for (final address in ['build-box', 'old-box']) {
      await bench.state.addHost(
        address,
        FakeAgentHost()..environment = 'env-$address',
      );
    }
    await sidebar.hideHosts([null, 'old-box']);
    await bench.state.removeHost('old-box');
    await tester.pumpAndSettle();
    expect(sidebar.value.hiddenHosts, [null]);
    expectThreads([]);
    await bench.state.removeHost('build-box');
    await tester.pumpAndSettle();
    expect(sidebar.value.hiddenHosts, isEmpty);
    expectThreads(['Fix login', 'Build the page']);
  });

  testWidgets('a lone agent host that is hidden can be shown again', (
    tester,
  ) async {
    final bench = await showProjects(tester);
    await bench.state.sidebar.hideHosts([null]);
    await tester.pumpAndSettle();
    expectThreads([]);
    await scope(tester, 'All agent hosts');
    expectThreads(['Fix login', 'Build the page']);
  });

  test('the scope is kept in the sidebar settings', () {
    const settings = SidebarSettings(
      projects: [
        (address: null, root: '/work/web'),
        (address: 'build-box', root: '/srv/api'),
      ],
      hiddenHosts: [null, 'old-box'],
    );
    final read = SidebarSettings.fromJson(settings.toJson());
    expect(read.projects, settings.projects);
    expect(read.hiddenHosts, settings.hiddenHosts);
  });
}
