import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_mentions.dart';
import 'package:liquid/src/agent/rich_text/prompt_chips.dart';
import 'package:liquid/src/agent/composer_trigger.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/session.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

ComposerTrigger? _at(String text, [int? caret]) => composerTriggerAt(
  TextEditingValue(
    text: text,
    selection: TextSelection.collapsed(offset: caret ?? text.length),
  ),
);

void main() {
  setUp(readPlainMarkdown);

  test(
    'a sign opens suggestions at the start of any word, up to the caret',
    () {
      for (final (text, sign, query, start) in [
        ('@src', '@', 'src', 0),
        ('Use /review', '/', 'review', 4),
        (r'Use $review', r'$', 'review', 4),
        ('line\n@a', '@', 'a', 5),
        ('日本語\u3000@src', '@', 'src', 4),
        ('请看，@src/a.ts，@b', '@', 'b', 13),
        ('@docs/说明，草稿', '@', 'docs/说明，草稿', 0),
        (r'请用，$review', r'$', 'review', 3),
        (r'$', r'$', '', 0),
      ]) {
        expect(_at(text), (
          sign: sign,
          query: query,
          start: start,
          end: text.length,
        ), reason: text);
      }
      expect(_at('see @src now', 6), (sign: '@', query: 's', start: 4, end: 6));
    },
  );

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
        ).where((chip) => chip.kind == PromptChipKind.file);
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

  Finder inMenu(String text) =>
      find.descendant(of: find.byType(MentionMenu), matching: find.text(text));

  Future<ChatBench> show(WidgetTester tester) => showChat(
    tester,
    transcript: [userMessage(1, 'Run the build'), reply(1, 'Done.')],
    turns: [turnOf(1)],
    prepare: (host) => host
      ..session.gitBackend.pathList = const [
        BridgePathEntry(path: 'README.md', directory: false, ignored: false),
        BridgePathEntry(
          path: 'docs/My notes.md',
          directory: false,
          ignored: false,
        ),
      ]
      ..catalogValue = const BridgeCatalog(
        commands: [
          BridgeSlashCommand(name: 'review', description: 'Review a change'),
          BridgeSlashCommand(name: 'fork', description: 'The provider’s own'),
        ],
        skills: [BridgeProviderSkill(name: 'tidy', description: 'Tidy up')],
      ),
  );

  Future<void> edit(ChatBench chat, String text, int caret) async {
    chat.tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: caret),
      ),
    );
    await chat.tester.pumpAndSettle();
  }

  testWidgets('a suggestion replaces only its own word and keeps the rest', (
    tester,
  ) async {
    final chat = await show(tester);
    await chat.type('Compare  with main');
    await edit(chat, 'Compare @READ with main', 13);
    await tap(tester, inMenu('README.md'));
    expect(chat.draft.text, 'Compare @README.md with main');
    expect(chat.draft.selection.baseOffset, 'Compare @README.md '.length);

    await edit(chat, '@note', 5);
    await tap(tester, inMenu('docs/My notes.md'));
    expect(chat.draft.text, '@"docs/My notes.md" ');

    await edit(chat, r'Compare $ti', 11);
    await key(tester, LogicalKeyboardKey.enter);
    expect(chat.draft.text, r'Compare $tidy ');
    expect(chat.actions, isNot(contains(startsWith('send'))));
  });

  testWidgets('Escape closes the suggestions of a word until another one, and '
      'moving the caret closes but never opens them', (tester) async {
    final chat = await show(tester);
    await chat.type('see @RE');
    expectOne(inMenu('README.md'));
    await key(tester, LogicalKeyboardKey.escape);
    await chat.type('see @REA');
    expectNone(find.byType(MentionMenu));
    await chat.type('see @REA @RE');
    expectOne(inMenu('README.md'));

    await edit(chat, 'see @REA @RE', 1);
    expectNone(find.byType(MentionMenu));
    await edit(chat, 'see @REA @RE', 12);
    expectNone(find.byType(MentionMenu));
  });

  testWidgets('/ offers T3’s own commands before the provider’s, and only the '
      'model inside a message', (tester) async {
    final chat = await show(tester);
    await chat.type('/');
    expectOne(inMenu('Switch response model for this thread'));
    expectOne(inMenu('Fork from the last response'));
    expectNone(inMenu('The provider’s own'));
    expect(
      tester.getTopLeft(inMenu('/model')).dy,
      lessThan(tester.getTopLeft(inMenu('/review')).dy),
    );
    expectOne(inMenu('Commands'));

    await chat.type('then /');
    expectOne(inMenu('/model'));
    expectNone(inMenu('/fork'));
    expectNone(inMenu('/review'));
  });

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
      expect(chat.actions, isNot(contains(startsWith('send'))));
    }
  });

  testWidgets('without a response /fork is not offered and says so', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.type('/');
    expectNone(inMenu('Fork from the last response'));
    await chat.enter('/fork ');
    expectOne(find.text('Cannot fork from the last response.'));
    expect(chat.draft.text, '/fork ');
  });
}
