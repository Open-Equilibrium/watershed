import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agents_section.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/right_panel.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/settings/client_pages.dart';
import 'package:liquid/src/settings/host_settings_pane.dart';
import 'package:liquid/src/theme/icons.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart';

final _macOS = TargetPlatformVariant.only(TargetPlatform.macOS);
final _rich = find.byType(LineField);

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

  test('the rich composer is on unless it was turned off', () {
    expect(ChatSettings.fromJson(const {}).richTextComposer, isTrue);
    final off = const ChatSettings().copyWith(richTextComposer: false);
    expect(ChatSettings.fromJson(off.toJson()).richTextComposer, isFalse);
  });

  testWidgets('the switch in Settings goes to plain text and back, with the '
      'same draft and message', (tester) async {
    final settings = ChatSettingsController(const ChatSettings());
    const typed = '# Plan\n- **one**\n- two';
    var chat = await show(tester, settings);
    await chat.type(typed);
    expectNone(chat.inComposer(find.textContaining('**', findRichText: true)));
    await pumpApp(tester, Scaffold(body: ChatPane(settings: settings)));
    await tap(
      tester,
      inside(
        find.widgetWithText(SettingRow, 'Rich text composer'),
        find.byType(SettingSwitch),
      ),
    );
    expect(settings.value.richTextComposer, isFalse);

    for (final rich in [false, true]) {
      settings.change(settings.value.copyWith(richTextComposer: rich));
      chat = await show(tester, settings);
      await chat.type(typed);
      expect(_rich, rich ? findsOneWidget : findsNothing);
      settings.change(settings.value.copyWith(richTextComposer: !rich));
      await tester.pumpAndSettle();
      expect(_rich, rich ? findsNothing : findsOneWidget);
      expect(chat.draft.text, typed);
      await chat.submit();
      expect(chat.actions, ['send $typed']);
    }
  });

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

  testWidgets('⇧Tab after a citation goes to its pencil, and Tab goes back', (
    tester,
  ) async {
    final chat = await show(tester);
    await chat.type('Why? ');
    chat.state.addCitation(
      const AssistantCitation(
        environmentId: fakeEnvironment,
        threadId: 'thread-1',
        messageId: '1',
        text: 'Use the cache',
        start: 0,
        end: 13,
        prefix: '',
        suffix: '',
      ),
    );
    await tester.pumpAndSettle();
    await chord(tester, LogicalKeyboardKey.shiftLeft, LogicalKeyboardKey.tab);
    expect(chat.composerFocused, isFalse);
    expect(
      find.descendant(
        of: find.byWidget(FocusManager.instance.primaryFocus!.context!.widget),
        matching: find.byIcon(LucideIcons.pencil),
      ),
      findsOneWidget,
    );
    await key(tester, LogicalKeyboardKey.tab);
    expect(chat.composerFocused, isTrue);
    expect(chat.draft.selection.baseOffset, chat.draft.text.length);
  }, variant: _macOS);

  testWidgets('a box is ticked and a code language chosen with the mouse', (
    tester,
  ) async {
    final chat = await show(tester);
    await chat.type('- [ ] a\n- [x] b\n\n```\nlet c\n```\nend');
    await tap(tester, chat.inComposer(find.byIcon(LucideIcons.square)));
    expect(chat.draft.text, startsWith('- [x] a\n- [x] b\n'));
    await tap(
      tester,
      chat.inComposer(find.bySemanticsLabel(RegExp('^Code language'))),
    );
    await tester.enterText(find.byType(TextField).last, 'rust');
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.enter);
    expect(chat.draft.text, contains('```rust\nlet c\n```'));
    expect(chat.draft.selection.textBefore(chat.draft.text), endsWith('let c'));
    expect(chat.composerFocused, isTrue);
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
    chat.draft.selection = const TextSelection.collapsed(offset: 7);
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
      await chat.press(LogicalKeyboardKey.keyZ, shift: true);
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
