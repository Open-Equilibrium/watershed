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

  Future<SessionState> showRepositories(
    WidgetTester tester,
    FakeAgentHost host, {
    FakeAgentHost? build,
  }) async {
    final session = SessionState(host);
    addTearDown(session.dispose);
    if (build != null) {
      build
        ..environment = 'env-build'
        ..hostName = 'Build box';
      await session.addHost('ws://build.local:3774', build);
    }
    await showShell(tester, session);
    await openDialog(tester);
    return session;
  }

  Future<void> search(WidgetTester tester, String text) async {
    await tester.enterText(find.byKey(const Key('repository search')), text);
    await tester.pump(const Duration(milliseconds: 500));
    await settle(tester);
  }

  Future<void> check(WidgetTester tester, String repository) =>
      tap(tester, find.byKey(Key('repository $repository')));

  String area() => kit.workspace.areas.value.first.id;

  Finder add() => find.byKey(const Key('add repositories'));

  testWidgets('checked repositories become one Source each in one History '
      'entry, and the notice opens the first one', (tester) async {
    final mac = FakeAgentHost()..gitProjectList = [acmeGitProject, siteProject];
    await showRepositories(tester, mac);

    expectOne(find.text('acme/api'));
    expectOne(find.text('acme/site'));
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
    await showRepositories(
      tester,
      mac,
      build: FakeAgentHost()..gitProjectList = [siteProject],
    );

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

  for (final fails in [false, true]) {
    testWidgets(
      'after esc a clone ${fails ? "reports an error" : "finishes adding its Source"}',
      (tester) async {
        final cloning = Completer<void>();
        final mac = FakeAgentHost()
          ..gitProjectList = [acmeGitProject]
          ..lookups['studio-north/brand'] = brandLookup
          ..gates['cloneProject'] = cloning;
        await showRepositories(tester, mac);
        await search(tester, 'studio-north/brand');
        expectOne(find.text('Not in your projects'));
        await check(tester, 'studio-north/brand');
        expectOne(find.text('/work'));
        await tester.tap(add());
        await tester.pump();
        expectOne(find.text('Cloning…'));
        await tester.sendKeyEvent(LogicalKeyboardKey.escape);
        await settle(tester);
        expectNone(find.byKey(const Key('add repository dialog')));
        expect(kit.fake.repositoryAdds, isEmpty);

        const error = 'GitHub denied studio-north/brand: no access';
        if (fails) mac.cloneError = error;
        cloning.complete();
        await settle(tester);
        expect(
          mac.calls,
          contains('clone https://github.com/studio-north/brand /work/brand'),
        );
        if (fails) {
          expectOne(
            find.text('Liquid did not add “studio-north/brand”: $error'),
          );
          expect(kit.fake.repositoryAdds, isEmpty);
        } else {
          expect(kit.fake.repositoryAdds.single.single.name, 'brand');
        }
      },
    );
  }

  testWidgets('a clone that fails shows T3’s error in its row, adds nothing '
      'and keeps the dialog open', (tester) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup
      ..cloneError = 'GitHub denied studio-north/brand: no access';
    await showRepositories(tester, mac);

    await search(tester, 'studio-north/brand');
    await check(tester, 'studio-north/brand');
    await tap(tester, add());
    await settle(tester);

    expectOne(find.text('GitHub denied studio-north/brand: no access'));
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
    final semantics = tester.ensureSemantics();
    await showRepositories(tester, mac);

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
    expectOne(
      find.bySemanticsLabel(RegExp(r'^studio-north/brand, .*, cloning$')),
    );
    cloning.complete();
    await settle(tester);
    expectOne(
      find.bySemanticsLabel(
        RegExp(r'^studio-north/brand, .*fatal: no access$'),
      ),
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
    await showRepositories(tester, mac);

    expectOne(find.text('Install the GitHub CLI (gh) on This Mac'));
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
    await showRepositories(
      tester,
      mac,
      build: FakeAgentHost()..gitProjectList = [acmeGitProject, siteProject],
    );

    expectOne(
      find.text(
        'GitHub is not signed in on This Mac, so it can’t read repositories.',
      ),
    );
    await check(tester, 'acme/api');
    expect(
      tester.widget<PrimaryButton>(add()).onPressed,
      isNotNull,
      reason: 'Add stays available',
    );
    expect(
      find.ancestor(
        of: find.byType(Segments<RepositoryFix>),
        matching: find.byType(FittedBox),
      ),
      findsNothing,
      reason: 'the fixes wrap instead of shrinking',
    );
    await tap(tester, find.text('Read through Build box'));
    await tap(tester, add());
    await settle(tester);

    final added = kit.fake.sourceList[area()]!.single;
    expect(kit.fake.readThroughs[added.id], 'env-build');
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

    expectOne(find.text('Already added'));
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
    await showRepositories(tester, mac, build: build);

    await search(tester, 'studio-north/brand');
    await tap(tester, find.byKey(const Key('read through')));
    expectOne(find.text(noCheckoutNote));
    await tap(tester, find.byKey(const Key('read through Build box')));
    await settle(tester);

    expectOne(
      inside(find.byKey(const Key('read through')), find.text('This Mac')),
    );
    expectOne(find.text('Clone to Build box'));
    await check(tester, 'studio-north/brand');
    expectOne(find.text('No folder yet'));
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

  testWidgets('a clone chosen for a host does not go to another host that '
      'took over its address', (tester) async {
    final mac = FakeAgentHost();
    final build = FakeAgentHost()..lookups['studio-north/brand'] = brandLookup;
    final session = await showRepositories(tester, mac, build: build);
    await tap(tester, find.byKey(const Key('read through')));
    await tap(tester, find.byKey(const Key('read through Build box')));
    await search(tester, 'studio-north/brand');
    await check(tester, 'studio-north/brand');

    final other = FakeAgentHost()..environment = 'env-other';
    await session.addHost('ws://build.local:3774', other);
    await settle(tester);
    await tap(tester, add());
    await settle(tester);

    expect(other.calls.where((call) => call.startsWith('clone')), isEmpty);
    expect(kit.fake.sourceList[area()] ?? const [], isEmpty);
    expectOne(find.byKey(const Key('add repository dialog')));
  });

  testWidgets('without any repository in the projects, the dialog says so and '
      'offers owner/name to clone one', (tester) async {
    final mac = FakeAgentHost()..gitProjectList = [];
    await showRepositories(tester, mac);

    expectOne(find.text('No GitHub repositories in your projects yet'));
    expectOne(find.text('Type owner/name to clone one.'));
  });

  testWidgets('Change… replaces the clone folder with the typed one', (
    tester,
  ) async {
    final mac = FakeAgentHost()
      ..gitProjectList = [acmeGitProject]
      ..lookups['studio-north/brand'] = brandLookup;
    await showRepositories(tester, mac);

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
    await showRepositories(tester, mac);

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
      inside(find.byKey(const Key('command center')), find.byType(TextField)),
      '>GitHub repository',
    );
    await tester.pump(const Duration(milliseconds: 300));
    await settle(tester);
    await tap(
      tester,
      inside(
        find.byKey(const Key('command center')),
        find.text('Add GitHub repository…'),
      ),
    );
    await settle(tester);

    expectOne(find.byKey(const Key('add repository dialog')));
  });
}
