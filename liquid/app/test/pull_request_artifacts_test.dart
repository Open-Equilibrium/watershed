import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/artifact_webkit.dart';
import 'package:liquid/src/agent/pull_request_artifacts.dart';
import 'package:liquid/src/agent/pull_request_tab.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart' as core;
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

core.PullRequestArtifact artifactOf(
  int number,
  String name, {
  String? markdown,
  String? htmlUpdated,
}) => core.PullRequestArtifact(
  number: number,
  name: name,
  author: 'ann',
  commit: 'abc1234def',
  markdown: markdown,
  htmlUpdated: htmlUpdated,
);

void main() {
  late List<(String, String)> previews;

  setUp(() {
    previews = [];
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    final view = PullRequestArtifacts.view;
    addTearDown(() => PullRequestArtifacts.view = view);
    PullRequestArtifacts.view = (page, name) {
      previews.add((page, name));
      return const SizedBox(key: Key('preview'));
    };
  });

  Future<FakeGit> show(
    WidgetTester tester,
    List<core.PullRequestArtifacts> pages, {
    bool offered = true,
  }) async {
    final git = FakeGit()..artifacts = pages;
    final state = SessionState(FakeAgentHost(git: git))
      ..chooseStartRoot(acmeRoot);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: PullRequestView(
          state: state,
          git: git,
          environment: fakeEnvironment,
          onRefresh: () async {},
          pr: pullRequestOf(),
          detail: pullRequestDetailOf(can: abilitiesOf(artifacts: offered)),
        ),
      ),
      size: const Size(420, 900),
    );
    await tester.pumpAndSettle();
    return git;
  }

  testWidgets('a host without artifacts offers no tab for them', (
    tester,
  ) async {
    final git = await show(tester, const [], offered: false);
    expectOne(find.text('Code'));
    expectNone(find.text('Artifacts'));
    expect(git.calls.where((call) => call.startsWith('artifact')), isEmpty);
  });

  testWidgets('a revision without artifacts says so', (tester) async {
    await show(tester, const [
      core.PullRequestArtifacts(items: [], more: false),
    ]);
    await tap(tester, find.text('Artifacts'));
    expectOne(find.text('No artifacts for this revision'));
  });

  testWidgets('a report unfolds its text, the next page replaces the list, and '
      'coming back to the tab keeps the page without reading again', (
    tester,
  ) async {
    final git = await show(tester, [
      core.PullRequestArtifacts(
        items: [artifactOf(1, 'Coverage', markdown: 'Covered 91 %')],
        more: true,
      ),
      core.PullRequestArtifacts(items: [artifactOf(9, 'Build')], more: false),
    ]);
    git.calls.clear();
    await tap(tester, find.text('Artifacts'));
    expect(git.calls, ['artifacts 1 of ${pullRequestDetailOf().headSha}']);
    expectOne(find.text('@ann'));
    expectOne(find.text('abc1234'));
    expectNone(find.text('Covered 91 %'));
    await tap(tester, find.text('Coverage'));
    expectOne(find.text('Covered 91 %'));
    expectOne(find.text('Open on GitHub'));

    await tap(tester, find.text('Next'));
    expectNone(find.text('Coverage'));
    expectOne(find.text('Build'));
    git.calls.clear();
    await tap(tester, find.text('Timeline'));
    expectNone(find.text('Build'));
    await tap(tester, find.text('Artifacts'));
    expectOne(find.text('Build'));
    expect(git.calls.where((call) => call.startsWith('artifact')), isEmpty);
  });

  testWidgets('a page shows as source until the person asks for its preview, '
      'and again after leaving the tab', (tester) async {
    final git = await show(tester, [
      core.PullRequestArtifacts(
        items: [artifactOf(2, 'Visual diff', htmlUpdated: 'today')],
        more: false,
      ),
    ]);
    git.artifactHtml = const BridgeArtifactHtml(
      source: '<script>shown</script>',
      page: '<script>sent</script>',
    );
    await tap(tester, find.text('Artifacts'));
    await tap(tester, find.text('Visual diff'));
    expect(git.calls.last, 'artifact 2 of page 1 from today');
    expectOne(find.text('<script>shown</script>'));
    expect(previews, isEmpty);

    await tap(tester, find.text('Preview'));
    expect(previews.last, ('<script>sent</script>', 'Visual diff'));
    expectNone(find.text('<script>shown</script>'));

    await tap(tester, find.text('Timeline'));
    expectNone(find.byKey(const Key('preview')));
    await tap(tester, find.text('Artifacts'));
    expectNone(find.byKey(const Key('preview')));
    expectOne(find.text('<script>shown</script>'));

    git
      ..calls.clear()
      ..artifacts = [
        core.PullRequestArtifacts(items: [artifactOf(3, 'Newer')], more: false),
      ];
    await tap(tester, find.byKey(const Key('pull request menu')));
    await tap(tester, find.text('Refresh'));
    expectOne(find.text('Newer'));
  });

  testWidgets('a page too large to show says that, and a failed read can be '
      'tried again', (tester) async {
    final git = await show(tester, [
      core.PullRequestArtifacts(
        items: [artifactOf(2, 'Visual diff', htmlUpdated: 'today')],
        more: false,
      ),
    ]);
    git.failures['pullRequestArtifacts'] = 'GitHub is offline.';
    await tap(tester, find.text('Artifacts'));
    expectOne(find.text('Could not load artifacts. GitHub is offline.'));
    await tap(tester, find.text('Try again'));
    expectNone(find.textContaining('Could not load artifacts'));
    await tap(tester, find.text('Visual diff'));
    expectOne(find.text('Preview unavailable'));
  });

  test('a previewed page is sealed: no network, no navigation, and nothing of '
      'it escapes its frame', () {
    final document = artifactDocument('"></iframe><script>top.x</script>&amp;');
    expect(document, contains("default-src 'none'"));
    expect(document, contains('<iframe sandbox="allow-scripts"'));
    expect('</iframe>'.allMatches(document), hasLength(1));
    expect(
      document,
      contains(
        'srcdoc="&quot;&gt;&lt;/iframe&gt;&lt;script&gt;top.x'
        '&lt;/script&gt;&amp;amp;"',
      ),
    );
    for (final (url, main, loaded, decision) in [
      ('about:blank', true, false, NavigationDecision.navigate),
      ('about:srcdoc', false, false, NavigationDecision.navigate),
      ('about:srcdoc', true, false, NavigationDecision.prevent),
      ('about:srcdoc', false, true, NavigationDecision.prevent),
      ('https://example.com', false, false, NavigationDecision.prevent),
      ('https://example.com', true, true, NavigationDecision.prevent),
    ]) {
      expect(
        artifactNavigation(
          NavigationRequest(url: url, isMainFrame: main),
          loaded: loaded,
        ),
        decision,
        reason: '$url $main $loaded',
      );
    }
  });
}
