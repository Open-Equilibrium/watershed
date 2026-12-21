import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/diff/diff_settings.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/settings/client_pages.dart';
import 'package:liquid/src/settings/host_pages.dart';
import 'package:liquid/src/settings/source_control_pane.dart';
import 'package:liquid/src/settings/worktrees_pane.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  Future<void> show(WidgetTester tester, Widget pane) =>
      pumpApp(tester, Scaffold(body: pane), size: const Size(1250, 1800));

  Future<void> edit(WidgetTester tester, String key, String text) async {
    await tester.enterText(find.byKey(Key(key)), text);
    tester.binding.focusManager.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
  }

  testWidgets(
    'diff defaults reset independently and survive a settings round trip',
    (tester) async {
      final settings = DiffSettingsController();
      await show(tester, DiffsPane(settings: settings));
      await tap(tester, find.text('Split'));
      await tap(tester, find.text('Collapsed'));
      await tap(tester, find.byType(Switch));
      final saved = DiffSettings.fromJson(settings.value.toJson());
      expect(
        (saved.layout, saved.filesCollapsed, saved.hideWhitespace),
        (DiffLayout.split, true, true),
      );
      for (final label in [
        'diff layout',
        'default diff file state',
        'diff whitespace changes',
      ]) {
        await tap(tester, find.byTooltip('Reset $label to default'));
      }
      expect(settings.value.toJson(), const DiffSettings().toJson());
    },
  );

  testWidgets(
    'a failed host save restores its previous value and the next setting still saves',
    (tester) async {
      final host = FakeAgentHost()..hostSettingsError = StateError('read only');
      await show(tester, ThreadsPane(host: host));
      await tap(tester, find.byKey(const Key('clone-into-host-folders')));
      expectOne(find.textContaining('Could not save the Threads settings'));
      expectNone(find.byTooltip('Reset clone into host folders to default'));
      host.hostSettingsError = null;
      await edit(tester, 'add-project-base-directory', ' /projects ');
      expect(host.hostSettingsValue.addProjectBaseDirectory, '/projects');
      expectNone(find.textContaining('Could not save'));
      await tap(
        tester,
        find.byTooltip('Reset add project base directory to default'),
      );
      expect(host.hostSettingsValue.addProjectBaseDirectory, isEmpty);
      await tap(tester, find.byKey(const Key('auto-settle-inactive')));
      expect(host.hostSettingsValue.settleAfterDays, isNull);
      await tap(tester, find.byTooltip('Reset auto-settle to default'));
      expect(host.hostSettingsValue.settleAfterDays, 7);
    },
  );

  testWidgets(
    'custom writing instructions save on blur and survive a mode reset',
    (tester) async {
      final host = FakeAgentHost();
      await show(tester, SourceControlPane(host: host));
      await tap(tester, find.text('Custom instructions'));
      await edit(tester, 'source-control-instructions', 'Use short titles.');
      expect(host.hostSettingsValue.customInstructions, 'Use short titles.');
      await tap(
        tester,
        find.byTooltip('Reset commit and pull request writing to default'),
      );
      expect(
        host.hostSettingsValue.writingMode,
        BridgeWritingMode.repoConventions,
      );
      await tap(tester, find.text('Custom instructions'));
      expectOne(find.text('Use short titles.'));
      await tap(tester, find.byKey(const Key('follow-templates')));
      expect(host.hostSettingsValue.followTemplates, isFalse);
      await tap(
        tester,
        find.byTooltip('Reset pull request templates to default'),
      );
      expect(host.hostSettingsValue.followTemplates, isTrue);
    },
  );

  testWidgets(
    'worktree prefixes and custom instructions have separate defaults',
    (tester) async {
      final host = FakeAgentHost();
      await show(tester, WorktreesPane(host: host));
      await edit(tester, 'branch-prefix', 'release');
      expect(host.hostSettingsValue.branchNamePrefix, 'release');
      await tap(tester, find.byTooltip('Reset branch prefix to default'));
      expect(host.hostSettingsValue.branchNamePrefix, 't3');
      await tap(tester, find.text('Custom instructions'));
      await edit(
        tester,
        'branch-naming-instructions',
        'Include the issue number',
      );
      expect(
        host.hostSettingsValue.branchNameInstructions,
        'Include the issue number',
      );
      await tap(
        tester,
        find.byTooltip('Reset branch naming instructions to default'),
      );
      expect(host.hostSettingsValue.branchNameInstructions, isEmpty);
      await tap(tester, find.byTooltip('Reset branch naming to default'));
      expectOne(find.text('t3'));
    },
  );
}
