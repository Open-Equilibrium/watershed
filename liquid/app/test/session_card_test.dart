import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/branch_menu.dart';
import 'package:liquid/src/agent/card_repositories.dart';
import 'package:liquid/src/agent/card_scripts.dart';
import 'package:liquid/src/agent/git_actions.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  testWidgets('repository and script labels reveal hidden characters', (
    tester,
  ) async {
    await pumpApp(
      tester,
      Scaffold(
        body: Column(
          children: [
            const RepositoriesSection(
              divided: false,
              repositories: [
                Repository(
                  name: 'api\u202e',
                  branch: 'dev\u200b',
                  repositoryPath: '/p',
                  cwd: '/p',
                  isRepository: true,
                  changedFiles: 0,
                  insertions: 0,
                  deletions: 0,
                ),
              ],
            ),
            ProjectScriptsSection(
              divided: false,
              onRun: (_) {},
              scripts: const [
                ProjectScript(
                  id: '1',
                  name: 'test\u2066',
                  icon: 'play',
                  command: 'test',
                ),
              ],
            ),
          ],
        ),
      ),
    );
    expectOne(find.text('api<U+202E>'));
    expectOne(find.text('dev<U+200B>'));
    expectOne(find.text('test<U+2066>'));
    expectOne(find.byTooltip('Run test<U+2066>'));
  });

  testWidgets('a folder that is not a Git repository shows no branch, Git '
      'actions, changes or repositories in the details', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    await pumpCard(
      tester,
      session: FakeSession()
        ..gitBackend = FakeGit(status: gitStatusOf(repository: false))
        ..repositoryList = [
          Repository(
            name: 'api',
            repositoryPath: '/p/api',
            cwd: '/p/api',
            isRepository: false,
            changedFiles: 0,
            insertions: 0,
            deletions: 0,
          ),
        ],
      height: 1200,
    );
    expectNone(find.byType(BranchRow));
    expectNone(find.byType(GitActionsControl));
    expectNone(find.byKey(const Key('changes-row')));
    expectNone(find.text('Repositories'));
    expectNone(find.text('Initialize Git'));
  });

  testWidgets('a host error keeps Git unavailable only for a thread with a '
      'branch', (tester) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    for (final (branch, offered) in [('fix/login', true), (null, false)]) {
      await pumpCard(
        tester,
        session: FakeSession()
          ..gitBackend = (FakeGit()..failures['watch'] = StateError('down')),
        branch: branch,
        height: 1200,
      );
      expect(
        find.text('Git unavailable'),
        offered ? findsOneWidget : findsNothing,
      );
      expectNone(find.byType(GitActionsControl));
    }
  });
}
