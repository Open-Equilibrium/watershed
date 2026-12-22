import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/github_accounts.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/settings/projects_pane.dart';
import 'package:liquid/src/settings/source_control_pane.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

const _acme = BridgeAccountOverride(
  kind: BridgeAccountRuleKind.owner,
  name: 'acme',
  account: 'home',
  signedIn: true,
);

void main() {
  Future<FakeAgentHost> show(
    WidgetTester tester,
    List<BridgeGitHubAccountHost> hosts,
  ) async {
    final host = FakeAgentHost()..accountHosts = hosts;
    await pumpApp(
      tester,
      Scaffold(body: SourceControlPane(host: host)),
      size: const Size(1250, 1800),
    );
    return host;
  }

  List<String> saves(FakeAgentHost host) => [
    for (final call in host.calls)
      if (call.startsWith('github account')) call,
  ];

  testWidgets('the default account follows the active login until one is '
      'chosen', (tester) async {
    final host = await show(tester, [accountHostOf()]);
    expectOne(find.text('Default account'));
    host.accountHosts = [accountHostOf(defaultAccount: 'home')];
    await tap(tester, find.text('Active gh account (work)'));
    await tap(tester, find.text('home'));
    expect(saves(host), ['github account github.com home']);
    expectOne(find.text('home'));

    host.accountHosts = [accountHostOf()];
    await tap(tester, find.text('home'));
    await tap(tester, find.text('Active gh account (work)'));
    expect(saves(host).last, 'github account github.com null');
  });

  testWidgets('an owner or a repository gets its own login, which can be '
      'changed and removed', (tester) async {
    final host = await show(tester, [accountHostOf()]);
    expectOne(
      find.text(
        'Every repository uses the default account. Add an override to use '
        'another login for one owner or repository.',
      ),
    );
    await tap(tester, find.text('Add override'));
    expectOne(find.text('Repository owners'));
    expectOne(find.text('Repositories'));
    host.accountHosts = [
      accountHostOf(overrides: [_acme], candidates: const []),
    ];
    await tap(tester, find.text('acme'));
    expect(saves(host), ['github account github.com owner acme home']);
    expectOne(find.text('All of this owner’s repositories'));

    await tap(tester, find.text('home'));
    await tap(tester, find.text('work'));
    expect(saves(host).last, 'github account github.com owner acme work');
    host.accountHosts = [accountHostOf()];
    await tap(tester, find.byTooltip('Remove override for acme'));
    expect(saves(host).last, 'github account github.com owner acme null');
    expectNone(find.byTooltip('Remove override for acme'));
  });

  testWidgets('a login that is gone, broken or outranked is said where it was '
      'chosen', (tester) async {
    final host = await show(tester, [
      accountHostOf(
        defaultAccount: 'gone',
        environmentVariable: 'GH_TOKEN',
        broken: const [
          BridgeBrokenAccount(account: 'old', error: 'token expired'),
          BridgeBrokenAccount(account: 'older'),
        ],
        overrides: const [
          BridgeAccountOverride(
            kind: BridgeAccountRuleKind.repository,
            name: 'acme/api',
            account: 'gone',
            signedIn: false,
          ),
        ],
      ),
    ]);
    for (final text in [
      'The chosen login is no longer signed in, so the active gh login is '
          'used.',
      'This login is no longer signed in, so acme/api uses the default '
          'account.',
      'old can’t be used: token expired',
      'older can’t be used: gh reports this login as invalid.',
      'GH_TOKEN is set on the server, so it overrides the account chosen here '
          'until it is unset.',
    ]) {
      expectOne(find.text(text));
    }
    await tap(tester, find.text('Use active login'));
    expect(saves(host), ['github account github.com null']);
  });

  testWidgets('one login has nothing to choose, and none says how to sign '
      'in', (tester) async {
    await show(tester, [
      accountHostOf(logins: const ['work']),
    ]);
    expectOne(find.text('Signed in as work'));
    expectNone(find.text('Default account'));
    expectNone(find.text('Overrides'));

    await show(tester, const []);
    expectOne(
      find.text(
        'Sign in with gh auth login on the server host, then rescan to choose '
        'accounts here.',
      ),
    );
  });

  testWidgets('a choice the host refuses leaves the one that holds and says '
      'so', (tester) async {
    final host = await show(tester, [accountHostOf()]);
    host.failures['setGithubAccount'] = 'offline';
    await tap(tester, find.text('Active gh account (work)'));
    await tap(tester, find.text('home'));
    expectOne(find.text('Active gh account (work)'));
    expectOne(find.textContaining('Could not save the GitHub account'));

    host.failures['githubAccounts'] = 'offline';
    await tap(tester, find.text('Rescan'));
    expectOne(find.textContaining('Could not read the GitHub accounts'));
    expectOne(find.text('Active gh account (work)'));
  });

  group('a project', () {
    const api = BridgeAccountProject(
      root: acmeRoot,
      repository: 'acme/api',
      inherited: 'work',
    );

    BridgeAccountOverride ruled(String account, {bool signedIn = true}) =>
        BridgeAccountOverride(
          kind: BridgeAccountRuleKind.repository,
          name: 'acme/api',
          account: account,
          signedIn: signedIn,
        );

    Future<FakeAgentHost> showProjects(
      WidgetTester tester,
      List<BridgeGitHubAccountHost> hosts,
    ) async {
      final host = FakeAgentHost()
        ..accountHosts = hosts
        ..projectList = const [
          BridgeHostProject(root: acmeRoot, title: 'acme-api'),
          BridgeHostProject(root: '/work/notes', title: 'notes'),
        ];
      await pumpApp(
        tester,
        Scaffold(body: ProjectsPane(host: host)),
        size: const Size(1250, 1800),
      );
      return host;
    }

    testWidgets('picks its own login or follows its owner again', (
      tester,
    ) async {
      final host = await showProjects(tester, [
        accountHostOf(projects: const [api]),
      ]);
      expectOne(find.text('GitHub account'));
      host.accountHosts = [
        accountHostOf(projects: const [api], overrides: [ruled('home')]),
      ];
      await tap(tester, find.text('Default (work)'));
      await tap(tester, find.text('home'));
      expect(saves(host), [
        'github account github.com repository acme/api home',
      ]);
      await tap(tester, find.text('home'));
      await tap(tester, find.text('Default (work)'));
      expect(
        saves(host).last,
        'github account github.com repository acme/api null',
      );
    });

    testWidgets('clears a login that is gone, tells a failed save, and asks '
        'nothing where one login is all there is', (tester) async {
      final host = await showProjects(tester, [
        accountHostOf(
          logins: const ['work'],
          projects: const [api],
          overrides: [ruled('left', signedIn: false)],
        ),
      ]);
      expectOne(
        find.text(
          'The chosen login is no longer signed in, so the default account is '
          'used.',
        ),
      );
      host.failures['setGithubAccount'] = 'offline';
      await tap(tester, find.text('Clear override'));
      expectOne(find.text('Could not save the GitHub account: offline'));

      await showProjects(tester, [
        accountHostOf(logins: const ['work'], projects: const [api]),
      ]);
      expectOne(find.text('notes'));
      expectNone(find.text('GitHub account'));
    });
  });
}
