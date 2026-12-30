import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_trigger.dart';
import 'package:liquid/src/agent/file_mentions.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/agent/rich_text/prompt_chips.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

ComposerTrigger? _at(String text, [int? caret]) => composerTriggerAt(
  TextEditingValue(
    text: text,
    selection: .collapsed(offset: caret ?? text.length),
  ),
);

void main() {
  setUp(readPlainMarkdown);

  test('paths, line references, addresses and amounts of money open none', () {
    for (final text in [
      'Run /tmp/build.sh',
      '/etc/hosts',
      'https://example.com/review',
      'mail me@home',
      'Check @terminal-1:12',
      'See @app.ts:42.',
      r'budget $9.99',
      r'only $5+tax',
      r'worth $3tn.',
      '£20+VAT/month',
      '@src ',
    ]) {
      expect(_at(text), isNull, reason: text);
    }
    expect(_at('/etc/hosts', 4), isNull);
  });

  test('a file mention reads back as exactly its path, whatever the path and '
      'the text around it', () {
    const paths = [
      'README.md',
      '/work/docs',
      'src',
      'lib/main.dart',
      'docs/My notes.md',
      'node_modules/@types/node',
      r'C:\Users\me\a "b".txt',
      r'src/$HOME/a$',
      'über/文書（草稿）.md',
      'notes/٣٤.',
      'render(x)',
    ];
    const parts = [
      ...['a', 'B', '7', '٣', '７', 'é', '文', '👍', ' ', '\t', '\u00a0', '"'],
      ...['\\', '/', '.', ',', ')', '(', '）', '（', '：', '@', r'$', '*', '`'],
      ...['[', ']', '](', '-', '_', "'", '~', '#', '>', '<', '…', '»'],
    ];
    final random = Random(1);
    for (var round = 0; round < 4000; round++) {
      final path = round < paths.length
          ? paths[round]
          : [
              for (var part = random.nextInt(9) + 1; part > 0; part--)
                parts[random.nextInt(parts.length)],
            ].join();
      final mention = fileMention(path);
      for (final (before, after) in [
        ('', ' '),
        (r'For $5 see ', r' or $6'),
        ('请看，', ' 。'),
      ]) {
        final chips = promptChips(
          '$before$mention$after',
          last: true,
          isSkill: (_) => true,
        ).where((chip) => chip.kind == .file);
        expect(chips, [
          (
            start: before.length,
            end: before.length + mention.length,
            kind: PromptChipKind.file,
            value: path,
          ),
        ], reason: '$before$mention$after');
      }
    }
    expect(fileMention('docs/README.md'), '@docs/README.md');
    expect(fileMention('docs/My notes.md'), '@"docs/My notes.md"');
    expect(fileMention(r'a"b\c'), r'@"a\"b\\c"');
  });

  Future<ChatBench> show(WidgetTester tester) => showChat(
    tester,
    transcript: [userMessage(1, 'Run the build'), reply(1, 'Done.')],
    turns: [turnOf(1)],
    prepare: (host) => host
      ..session.gitBackend.pathList = const [
        FileEntry(path: 'README.md', directory: false, ignored: false),
        FileEntry(path: 'docs/My notes.md', directory: false, ignored: false),
      ]
      ..catalogValue = const BridgeCatalog(
        commands: [
          BridgeSlashCommand(name: 'review', description: 'Review a change'),
          BridgeSlashCommand(name: 'fork', description: 'The provider’s own'),
        ],
        skills: [BridgeProviderSkill(name: 'tidy', description: 'Tidy up')],
      ),
  );

  testWidgets(
    '/model opens the model picker and leaves the rest of the draft',
    (tester) async {
      final chat = await show(tester);
      await chat.enter('Fix it /mod');
      expect(chat.draft.text, 'Fix it ');
      expectOne(find.text('Search models...'));
    },
  );

  testWidgets('/fork forks from the last response, picked or typed out', (
    tester,
  ) async {
    for (final typed in ['/fo', '/fork ']) {
      final chat = await show(tester);
      await chat.enter(typed);
      expect(chat.session.calls, contains('fork 1'), reason: typed);
      expect(chat.state.open.value.thread, chat.session.forks.single);
      expect(chat.actions, isNot(contains(startsWith('send'))));
    }
  });

  testWidgets('a suggestion replaces only its own word', (tester) async {
    final chat = await show(tester);
    await chat.type('Compare  with main');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'Compare @READ with main',
        selection: .collapsed(offset: 13),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, inside(find.byType(MentionMenu), find.text('README.md')));
    expect(chat.draft.text, 'Compare @README.md with main');
  });
}
