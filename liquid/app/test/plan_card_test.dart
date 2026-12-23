import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/plan_text.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/workspace/markdown_export.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _long = [
  '# Fix the login!',
  '',
  '## Summary',
  '',
  for (var step = 1; step <= 30; step++) 'Step $step',
].join('\n');

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(WidgetTester tester, String plan) => showChat(
    tester,
    transcript: [
      userMessage(1, 'Go'),
      chatItem(item(2, .proposedPlan, ended: true), 1, plan),
    ],
    turns: [turnOf(1)],
  );

  Future<void> act(WidgetTester tester, String action) async {
    await tap(tester, find.byTooltip('Plan actions'));
    await tap(tester, find.text(action));
  }

  testWidgets('a long plan shows its start until it is expanded', (
    tester,
  ) async {
    await show(tester, _long);
    expectOne(find.text('Fix the login!'));
    expectOne(find.text('Step 10'));
    expectNone(find.text('Step 11'));
    await tap(tester, find.text('Expand plan'));
    expectOne(find.text('Step 30'));
    expectNone(find.text('Summary'));
    await tap(tester, find.text('Collapse plan'));
    expectNone(find.text('Step 30'));

    await show(tester, '1. Read\n2. Write');
    expectOne(find.text('Proposed plan'));
    expectNone(find.text('Expand plan'));
  });

  testWidgets('finding a word in the hidden part of a plan expands it', (
    tester,
  ) async {
    final chat = await show(tester, _long);
    await chat.press(.keyF);
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'Step 30',
    );
    await tester.pumpAndSettle();
    expectOne(find.text('1/1'));
    expectOne(find.text('Collapse plan'));
    expectNone(find.text('Expand plan'));
  });

  testWidgets('a plan downloads as a Markdown file', (tester) async {
    final saved = <String, String>{};
    final (location, write) = (
      ExportPlatform.saveLocation,
      ExportPlatform.write,
    );
    ExportPlatform.saveLocation = (name) async => '/home/$name';
    ExportPlatform.write = (path, text) async => saved[path] = text;
    addTearDown(() {
      ExportPlatform.saveLocation = location;
      ExportPlatform.write = write;
    });
    await show(tester, _long);
    await act(tester, 'Download as markdown');
    expect(saved, {'/home/fix-the-login.md': '$_long\n'});
  });

  testWidgets('a plan is saved in the thread’s folder; a failed save keeps the '
      'dialog open', (tester) async {
    final chat = await show(tester, _long);
    chat.session.fileShellValue = const BridgeFileShell(
      folder: '/trees/login',
      reveal: 'finder',
      remoteTargets: [],
    );
    await act(tester, 'Save to workspace');
    expectOne(find.text('Enter a path relative to /trees/login.'));
    final path = find.byKey(const Key('plan path'));
    await typeInto(tester, path, ' ');
    await tap(tester, find.text('Save'));
    expectOne(path);
    await typeInto(tester, path, 'docs/plan.md');
    chat.session.writeError = 'read-only';
    await tap(tester, find.text('Save'));
    expectOne(find.text('Could not save plan: read-only'));
    chat.session.writeError = null;
    await tap(tester, find.text('Save'));
    expectNone(path);
    expect(chat.session.files['docs/plan.md'], '$_long\n');
    await act(tester, 'Save to workspace');
    expectOne(find.text('docs/plan.md'));
  });

  test('a plan’s file name comes from its title', () {
    for (final (plan, name) in [
      ('# Fix the "login" page.', 'fix-the-login-page.md'),
      ('Intro\n\n## Über uns ##\n\nText', 'über-uns.md'),
      ('```\n# not a title\n```\nText', 'plan.md'),
      ('# NUL', 'nul-plan.md'),
      ('# ${'a' * 300}', '${'a' * 240}.md'),
    ]) {
      expect(PlanText(plan).fileName, name);
    }
  });

  test('a preview that ends in a code block closes it', () {
    final code = [for (var line = 0; line < 30; line++) 'line $line'];
    final plan = PlanText(['# Plan', '~~~sh', ...code, '~~~'].join('\n'));
    expect(plan.preview, endsWith('line 8\n~~~\n\n...'));
  });

  test('a diagram a preview cuts off stays open, so it is read as code', () {
    final code = [for (var line = 0; line < 30; line++) 'A$line --> B'];
    final cut = PlanText(
      ['```mermaid', ...code, '```', '~~~sh', 'ls'].join('\n'),
    );
    expect(cut.preview, endsWith('A8 --> B\n\n...'));
    final whole = PlanText(
      ['```mermaid', 'A --> B', '```', '~~~sh', ...code].join('\n'),
    );
    expect(whole.preview, endsWith('A5 --> B\n~~~\n\n...'));
  });
}
