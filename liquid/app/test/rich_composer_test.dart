import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agents_section.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/right_panel.dart';
import 'package:liquid/src/rust/api/session.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart';

final _macOS = TargetPlatformVariant.only(.macOS);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(
    WidgetTester tester, [
    ChatSettingsController? settings,
  ]) => showChat(
    tester,
    chat: settings,
    threads: [
      threadOf('thread-1', title: 'Feeds'),
      threadOf('thread-3', title: 'Ops'),
    ],
    prepare: (host) => host
      ..agentList = [agentOf('news-bot', thread: 'thread-2')]
      ..session.files['README.md'] = '# Read me\n'
      ..catalogValue = const BridgeCatalog(
        commands: [],
        skills: [BridgeProviderSkill(name: 'tidy', description: 'Tidy up')],
      ),
  );

  testWidgets('files, offered skills and agents are chips, other names stay '
      'text, and a file opens', (tester) async {
    final chat = await show(tester);
    const typed = r'@news-bot see @docs/README.md with $tidy in $HOME for $20 ';
    await chat.type(typed);
    Finder shown(String text) => chat.inComposer(find.text(text));
    expectOne(shown('README.md'));
    expectOne(shown('tidy'));
    expectOne(chat.inComposer(find.byType(AgentIcon)));
    expectNone(shown('HOME'));
    expect(chat.draft.text, typed);
    for (final (draft, agent) in [
      ('  @news-bot hi', true),
      ('@news-bot, hi', false),
      ('ask @news-bot about it', false),
      ('hi\n@news-bot about it', false),
      ('- @news-bot about it', false),
    ]) {
      await chat.type(draft);
      expect(
        chat.inComposer(find.byType(AgentIcon)),
        agent ? findsOneWidget : findsNothing,
        reason: draft,
      );
    }
    await chat.type(typed);
    await tap(tester, shown('README.md'));
    expect(
      inside(find.byType(RightPanel), find.text('README.md')),
      findsWidgets,
    );
  }, variant: _macOS);

  testWidgets('each thread keeps its own steps back', (tester) async {
    final chat = await show(tester);
    const pause = Duration(seconds: 2);
    await chat.type('one');
    await tester.pump(pause);
    await chat.type('one two');
    await tester.pump(pause);
    await tap(tester, find.text('Ops'));
    await chat.type('other');
    await tester.pump(pause);
    await undo(tester);
    expect(chat.draft.text, isEmpty);
    await undo(tester);
    expect(chat.draft.text, isEmpty);
    await tap(tester, find.text('Feeds'));
    expect(chat.draft.text, 'one two');
    chat.draft.selection = const .collapsed(offset: 7);
    await tap(tester, chat.composer);
    await undo(tester);
    expect(chat.draft.text, 'one');
  }, variant: _macOS);

  testWidgets('a pasted key is in no text a screen reader or a step back can '
      'reach, rich or plain', (tester) async {
    for (final rich in [true, false]) {
      final semantics = tester.ensureSemantics();
      final chat = await show(
        tester,
        ChatSettingsController(ChatSettings(richTextComposer: rich)),
      );
      await chat.type('- use ');
      await chat.paste('**this**\n${fakeKey()}');
      expect(chat.draft.text, startsWith('- use **this**'));
      await undo(tester);
      await undo(tester);
      await chat.press(.keyZ, shift: true);
      expect(chat.draft.text, isNot(contains('ghp')));
      expect(
        tester.getSemantics(find.byType(MaterialApp)).toStringDeep(),
        isNot(contains('ghp')),
      );
      expect(chat.keys, hasLength(1));
      semantics.dispose();
    }
  }, variant: _macOS);
}
