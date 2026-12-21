import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/repository_add_model.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const siteProject = BridgeHostProject(
  root: '/work/site',
  title: 'site',
  remoteUrl: 'https://github.com/acme/site.git',
);

const brand = BridgeGitHubRepository(
  nameWithOwner: 'studio-north/brand',
  url: 'https://github.com/studio-north/brand',
  sshUrl: 'git@github.com:studio-north/brand.git',
  renamed: false,
);

const brandLookup = BridgeGitHubRepositoryLookup(repository: brand);

const noCheckoutNote = 'No checkout here · Clone';

Future<void> settle(WidgetTester tester) async {
  await tester.pumpAndSettle();
  await tester.pumpAndSettle();
}

void main() {
  final kit = PageKit(statusBar: true);

  Future<void> showShell(WidgetTester tester, SessionState session) =>
      kit.show(tester, const [], session: session);

  Future<void> openDialog(WidgetTester tester) async {
    await tester.tap(find.byTooltip('New Page or Source').first);
    await settle(tester);
    await tap(tester, find.byKey(const Key('add source')));
    await tap(tester, find.byKey(const Key('add repository')));
    await settle(tester);
    expectOne(find.byKey(const Key('add repository dialog')));
  }

  Future<void> search(WidgetTester tester, String text) async {
    await tester.enterText(find.byKey(const Key('repository search')), text);
    await tester.pump(const Duration(milliseconds: 500));
    await settle(tester);
  }

  Future<void> check(WidgetTester tester, String repository) =>
      tap(tester, find.byKey(Key('repository $repository')));

  Future<void> addHost(
    SessionState session,
    FakeAgentHost host, {
    required String environment,
    required String name,
  }) async {
    host
      ..environment = environment
      ..hostName = name;
    await session.addHost('ws://$name.local:3774', host);
  }

  String area() => kit.workspace.areas.value.first.id;

  Finder add() => find.byKey(const Key('add repositories'));

  testWidgets('checked repositories become one Source each in one History '
      'entry, and the notice opens the first one', (tester) async {
    final mac = FakeAgentHost()..gitProjectList = [acmeGitProject, siteProject];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    expect(find.text('acme/api'), findsOneWidget);
    expect(find.text('acme/site'), findsOneWidget);
    final semantics = tester.ensureSemantics();
    await check(tester, 'acme/api');
    expect(
      tester.getSemantics(find.byKey(const Key('repository acme/api'))),
      isSemantics(label: 'acme/api, on This Mac', isChecked: true),
    );
    semantics.dispose();
    await check(tester, 'acme/site');
    await tap(tester, add());
    await settle(tester);

    expect(kit.fake.repositoryAdds, hasLength(1));
    expect(
      [
        for (final repository in kit.fake.repositoryAdds.single)
          repository.name,
      ],
      ['api', 'site'],
    );
    final added = kit.fake.sourceList[area()]!;
    expect([for (final source in added) source.name], ['api', 'site']);
    expect(
      [for (final source in added) kit.fake.readThroughs[source.id]],
      ['env-fake', 'env-fake'],
      reason: 'Read through stays on this device, on the chosen host',
    );
    expect(
      kit.workspace.open.value?.source,
      isNull,
      reason: 'a late result never moves the open page',
    );
    await tap(tester, find.byKey(const Key('status open')));
    expect(kit.workspace.open.value?.source, added.first.id);
    expect(kit.workspace.open.value?.list, BridgeSourceList.pullRequests);
    expectNone(find.byKey(const Key('add repository dialog')));
  });

  testWidgets('each checked repository reads through a host that holds it, '
      'the chosen one first', (tester) async {
    final mac = FakeAgentHost()..gitProjectList = [acmeGitProject];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await addHost(
      session,
      FakeAgentHost()..gitProjectList = [siteProject],
      environment: 'env-build',
      name: 'Build box',
    );
    await showShell(tester, session);
    await openDialog(tester);

    await check(tester, 'acme/api');
    await check(tester, 'acme/site');
    await tap(tester, add());
    await settle(tester);

    final added = {
      for (final source in kit.fake.sourceList[area()]!)
        source.name: kit.fake.readThroughs[source.id],
    };
    expect(added, {'api': 'env-fake', 'site': 'env-build'});
  });

  testWidgets('a repository no project holds is cloned into the folder beside '
      'its project and added when the clone ends, even after esc', (
    tester,
  ) async {
    final cloning = Completer<void>();
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup
      ..gates['cloneProject'] = cloning;
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    await search(tester, 'studio-north/brand');
    expect(find.text('Not in your projects'), findsOneWidget);
    await check(tester, 'studio-north/brand');
    expect(find.text('/work'), findsOneWidget);
    await tester.tap(add());
    await tester.pump();
    expect(find.text('Cloning…'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expectNone(find.byKey(const Key('add repository dialog')));
    expect(kit.fake.repositoryAdds, isEmpty);

    cloning.complete();
    await settle(tester);
    expect(
      mac.calls,
      contains('clone https://github.com/studio-north/brand /work/brand'),
    );
    expect(kit.fake.repositoryAdds.single.single.name, 'brand');
  });

  testWidgets('a clone that fails after esc is reported, since the dialog '
      'can no longer show it', (tester) async {
    final cloning = Completer<void>();
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup
      ..gates['cloneProject'] = cloning;
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    await search(tester, 'studio-north/brand');
    await check(tester, 'studio-north/brand');
    await tester.tap(add());
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expectNone(find.byKey(const Key('add repository dialog')));

    mac.cloneError = 'GitHub denied studio-north/brand: no access';
    cloning.complete();
    await settle(tester);

    expect(
      find.text(
        'Liquid did not add “studio-north/brand”: '
        'GitHub denied studio-north/brand: no access',
      ),
      findsOneWidget,
    );
    expect(kit.fake.repositoryAdds, isEmpty);
  });

  testWidgets('a clone that fails shows T3’s error in its row, adds nothing '
      'and keeps the dialog open', (tester) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup
      ..cloneError = 'GitHub denied studio-north/brand: no access';
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    await search(tester, 'studio-north/brand');
    await check(tester, 'studio-north/brand');
    await tap(tester, add());
    await settle(tester);

    expect(
      find.text('GitHub denied studio-north/brand: no access'),
      findsOneWidget,
    );
    expectOne(find.byKey(const Key('add repository dialog')));
    expect(kit.fake.repositoryAdds, isEmpty);
  });

  testWidgets('a screen reader checks a row by activating it and hears its '
      'clone progress and failure', (tester) async {
    final cloning = Completer<void>();
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup
      ..gates['cloneProject'] = cloning
      ..cloneError = 'fatal: no access';
    final session = SessionState(mac);
    addTearDown(session.dispose);
    final semantics = tester.ensureSemantics();
    await showShell(tester, session);
    await openDialog(tester);

    tester.semantics.tap(find.semantics.byLabel('acme/api, on This Mac'));
    await settle(tester);
    expect(
      tester.getSemantics(find.byKey(const Key('repository acme/api'))),
      matchesSemantics(
        label: 'acme/api, on This Mac',
        isChecked: true,
        hasCheckedState: true,
        isEnabled: true,
        hasEnabledState: true,
        hasTapAction: true,
      ),
    );

    await search(tester, 'studio-north/brand');
    await check(tester, 'studio-north/brand');
    await tester.tap(add());
    await tester.pump();
    expect(
      find.bySemanticsLabel(RegExp(r'^studio-north/brand, .*, cloning$')),
      findsOneWidget,
    );
    cloning.complete();
    await settle(tester);
    expect(
      find.bySemanticsLabel(RegExp(r'^studio-north/brand, .*fatal: no access$')),
      findsOneWidget,
    );
    semantics.dispose();
  });

  testWidgets('a Read through host without the GitHub CLI says to install '
      'it there', (tester) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..githubStatusValue = const BridgeGitHubStatus(
        state: BridgeGitHubState.cliMissing,
      );
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    expect(
      find.text('Install the GitHub CLI (gh) on This Mac'),
      findsOneWidget,
    );
  });

  testWidgets('a Read through host that is not signed in to GitHub explains '
      'why, offers its fixes as segments, and Add stays available', (
    tester,
  ) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..githubStatusValue = const BridgeGitHubStatus(
        state: BridgeGitHubState.signedOut,
        login: null,
      );
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await addHost(
      session,
      FakeAgentHost()..gitProjectList = [acmeGitProject, siteProject],
      environment: 'env-build',
      name: 'Build box',
    );
    await showShell(tester, session);
    await openDialog(tester);

    expect(
      find.text(
        'GitHub is not signed in on This Mac, so it can’t read repositories.',
      ),
      findsOneWidget,
    );
    await check(tester, 'acme/api');
    expect(
      tester.widget<PrimaryButton>(add()).onPressed,
      isNotNull,
      reason: 'Add stays available',
    );
    await tap(tester, find.text('Read through Build box'));
    await tap(tester, add());
    await settle(tester);

    final added = kit.fake.sourceList[area()]!.single;
    expect(kit.fake.readThroughs[added.id], 'env-build');
  });

  testWidgets('the fix segments are wrapped, never scaled down to fit', (
    tester,
  ) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..githubStatusValue = const BridgeGitHubStatus(
        state: BridgeGitHubState.signedOut,
        login: null,
      );
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await addHost(
      session,
      FakeAgentHost()..gitProjectList = [siteProject],
      environment: 'env-build',
      name: 'Build box',
    );
    await showShell(tester, session);
    await openDialog(tester);

    expect(find.text('Read through Build box'), findsOneWidget);
    expect(
      find.ancestor(
        of: find.byType(Segments<RepositoryFix>),
        matching: find.byType(FittedBox),
      ),
      findsNothing,
    );
  });

  testWidgets('a repository already in the Workspace is dimmed and cannot be '
      'checked', (tester) async {
    final mac = FakeAgentHost()..gitProjectList = [acmeGitProject];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await kit.fake.addRepositories(
      area: area(),
      repositories: const [BridgeSourceRepository(owner: 'Acme', name: 'API')],
    );
    await settle(tester);
    await openDialog(tester);

    expect(find.text('Already added'), findsOneWidget);
    await check(tester, 'acme/api');
    expect(tester.widget<PrimaryButton>(add()).onPressed, isNull);
    expect(
      find.byTooltip('Check a repository first'),
      findsOneWidget,
      reason: 'Add stays visible and says why it cannot run',
    );
  });

  testWidgets('a host without a checkout says so in Read through; Clone '
      'there only clones into that host, whose Read through the Source takes '
      'when the clone ends', (tester) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup;
    final build = FakeAgentHost()..gitProjectList = [];
    final clone = Completer<void>();
    build.gates['cloneProject'] = clone;
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await addHost(session, build, environment: 'env-build', name: 'Build box');
    await showShell(tester, session);
    await openDialog(tester);

    await search(tester, 'studio-north/brand');
    await tap(tester, find.byKey(const Key('read through')));
    expect(find.text(noCheckoutNote), findsOneWidget);
    await tap(tester, find.byKey(const Key('read through Build box')));
    await settle(tester);

    expect(
      find.descendant(
        of: find.byKey(const Key('read through')),
        matching: find.text('This Mac'),
      ),
      findsOneWidget,
    );
    expect(find.text('Clone to Build box'), findsOneWidget);
    await check(tester, 'studio-north/brand');
    expect(find.text('No folder yet'), findsOneWidget);
    await tap(tester, find.text('Change…'));
    await tester.enterText(
      find.byKey(const Key('clone folder field')),
      '/Users/akim/Projects',
    );
    await settle(tester);
    await tester.tap(add());
    await tester.pump();
    await tester.pump();
    expect(kit.fake.sourceList[area()] ?? const [], isEmpty);
    clone.complete();
    await settle(tester);

    expect(
      build.calls,
      contains(
        'clone https://github.com/studio-north/brand '
        '/Users/akim/Projects/brand',
      ),
    );
    expect(mac.calls.where((call) => call.startsWith('clone')), isEmpty);
    final added = kit.fake.sourceList[area()]!.single;
    expect(kit.fake.readThroughs[added.id], 'env-build');
  });

  testWidgets('without any repository in the projects, the dialog says so and '
      'offers owner/name to clone one', (tester) async {
    final mac = FakeAgentHost()..gitProjectList = [];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    expect(
      find.text('No GitHub repositories in your projects yet'),
      findsOneWidget,
    );
    expect(find.text('Type owner/name to clone one.'), findsOneWidget);
  });

  testWidgets('Change… replaces the clone folder with the typed one', (
    tester,
  ) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup;
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    await search(tester, 'studio-north/brand');
    await check(tester, 'studio-north/brand');
    await tap(tester, find.text('Change…'));
    await tester.enterText(
      find.byKey(const Key('clone folder field')),
      '/Users/akim/Projects',
    );
    await settle(tester);
    await tap(tester, add());
    await settle(tester);

    expect(
      mac.calls,
      contains(
        'clone https://github.com/studio-north/brand '
        '/Users/akim/Projects/brand',
      ),
    );
  });

  testWidgets('↓ enters the rows, Space checks one, and ⏎ runs Add', (
    tester,
  ) async {
    final mac = FakeAgentHost()..gitProjectList = [acmeGitProject, siteProject];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    await openDialog(tester);

    await tap(tester, find.byKey(const Key('repository search')));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);

    expect(
      [
        for (final repository in kit.fake.repositoryAdds.single)
          repository.name,
      ],
      ['api'],
    );
  });

  testWidgets('the Command Center’s Add GitHub repository… opens the same '
      'dialog', (tester) async {
    final mac = FakeAgentHost()..gitProjectList = [acmeGitProject];
    final session = SessionState(mac);
    addTearDown(session.dispose);
    await showShell(tester, session);
    kit.workspace.open.value = OpenPage(
      area(),
      kit.fake.pages[area()]!.single.id,
    );
    await settle(tester);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await settle(tester);
    await tester.enterText(
      find.descendant(
        of: find.byKey(const Key('command center')),
        matching: find.byType(TextField),
      ),
      '>GitHub repository',
    );
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    await tap(
      tester,
      find.descendant(
        of: find.byKey(const Key('command center')),
        matching: find.text('Add GitHub repository…'),
      ),
    );
    await settle(tester);

    expectOne(find.byKey(const Key('add repository dialog')));
  });
}
