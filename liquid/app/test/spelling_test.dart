import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/secured_key.dart';
import 'package:liquid/src/comment_field.dart';
import 'package:liquid/src/editing/spell_checker.dart';
import 'package:liquid/src/pasted_keys/pasted_keys.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';

import 'chat_kit.dart';
import 'core_kit.dart';
import 'focus_kit.dart';
import 'line_kit.dart';
import 'mac_input.dart';
import 'section_editor_test.dart' show Section, paragraph, type;

void main() {
  final mac = TargetPlatformVariant.only(.macOS);
  final checked = <String>[];
  final learned = <Object?>[];
  setUp(() async {
    checked.clear();
    learned.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('liquid/spelling'), (
          call,
        ) async {
          switch (call.method) {
            case 'settings':
              return {
                'enabled': true,
                'languages': {'fr': 'French', 'en': 'English'},
                'preferred': ['en'],
              };
            case 'check':
              final text = (call.arguments as Map)['text'] as String;
              checked.add(text);
              return [
                for (final match in RegExp('recieve|custo').allMatches(text))
                  [match.start, match.end],
              ];
            case 'guesses':
              return ['receive'];
            case 'learn':
              learned.add(call.arguments);
          }
          return null;
        });
    await checker.refresh();
  });
  testWidgets('a Page without dictionaries offers installation help', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('recieve')]);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('liquid/spelling'),
          (_) async => {
            'languages': <String, String>{},
            'install': 'Install hunspell-en-us',
          },
        );
    await checker.refresh();
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.text('Spelling'));
    expect(find.text('Install hunspell-en-us'), findsOneWidget);
    expect(checker.available(null), isFalse);
  });
  testWidgets('spelling follows the visible part of a long Section', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [
      TextPart(
        ['Start', for (var i = 0; i < 500; i++) 'Line $i', 'End'].join('\n'),
      ),
    ]);
    final editor = tester.state<SectionEditorState>(
      find.byType(SectionEditor).first,
    );
    editor.focus.requestFocus();
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(checked, contains('Start'));
    expect(checked, isNot(contains('End')));
    final scroll = Scrollable.of(editor.context).position;
    scroll.jumpTo(scroll.maxScrollExtent);
    await tester.pumpAndSettle();
    await tester.pump(const Duration(seconds: 1));
    expect(checked, contains('End'));
  });
  for (final (modifier, key) in [
    (LogicalKeyboardKey.controlLeft, LogicalKeyboardKey.enter),
    (LogicalKeyboardKey.shiftLeft, LogicalKeyboardKey.f10),
  ]) {
    testWidgets(
      'spelling skips the current word and corrects through the menu with ${key.keyLabel}',
      (tester) async {
        final section = Section([paragraph('We recieve cust')]);
        final editor = await section.pump(tester);
        editor.place((para: 0, offset: 15));
        await type(tester, 'o');
        await tester.pump(const Duration(seconds: 1));
        expect(lineField(tester).widget.marks.single.wave, isTrue);
        editor.place((para: 0, offset: 6));
        await chord(tester, modifier, key);
        await tap(tester, find.text('receive'));
        expect(section.texts, ['We receive custo']);
      },
      variant: mac,
    );
  }
  testWidgets('navigation skips folded prose and keeps untouched waves', (
    tester,
  ) async {
    final section = Section([
      paragraph('Start'),
      paragraph('Details', style: .folded),
      paragraph('recieve hidden', indent: 1),
      paragraph('recieve', marks: [const BridgeMark(kind: .bold)]),
    ]);
    final editor = await section.pump(tester);
    editor.place((para: 0, offset: 0));
    await tester.pump(const Duration(seconds: 1));
    await type(tester, 'x');
    await tester.pump();
    expect(
      lineField(tester).widget.marks.single.range.start,
      section.model.marker(3),
    );
    await chord(tester, .metaLeft, .semicolon);
    expect(editor.caret.para, 3);
    await chord(tester, .controlLeft, .enter);
    await tap(tester, find.text('receive'));
    expect(section.model.paras.last.marksAt(0).keys, [BridgeMarkKind.bold]);
    await chord(tester, .metaLeft, .semicolon);
    expect(tester.takeAnnouncements().last.message, 'No misspellings');
  }, variant: mac);
  testWidgets('only changed prose goes back to the checker after composition', (
    tester,
  ) async {
    final section = Section([
      paragraph('Hello '),
      paragraph(r'TASK-12 abc.xyz/path $sum$'),
      paragraph('ignored', marks: [const BridgeMark(kind: .code)]),
      paragraph('unchanged'),
    ]);
    final editor = await section.pump(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(checked, ['Hello ', 'unchanged']);
    editor.place((para: 0, offset: 6));
    final input = macOf(tester)..hear();
    await input.compose('に');
    await tester.pump(const Duration(seconds: 1));
    expect(checked, hasLength(2));
    await input.confirm();
    await tester.pump(const Duration(seconds: 1));
    expect(checked.last, 'Hello に');
  });
  testWidgets('next misspelling goes from the title into Page text', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('We recieve this.')]);
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.text('Spelling'));
    expect(find.text('French'), findsNothing);
    expect(
      tester.getTopLeft(find.text('Off')).dy,
      lessThan(tester.getTopLeft(find.text('English')).dy),
    );
    await tap(tester, find.text('English'));
    expect(
      kit.workspace
          .pages(kit.workspace.open.value!.area)
          .value
          .singleWhere((page) => page.id == kit.page)
          .spelling,
      'en',
    );
    final title = find.byKey(const Key('page-title'));
    await typeInto(tester, title, 'recieve ');
    await chord(tester, .metaLeft, .semicolon);
    final editor = tester.state<SectionEditorState>(
      find.byType(SectionEditor).first,
    );
    expect(
      editor.model.field.selection.textInside(editor.model.field.text),
      'recieve',
    );
    await chord(tester, .metaLeft, .semicolon);
    expect(
      tester
          .widget<TextField>(title)
          .controller!
          .selection
          .textInside('recieve '),
      'recieve',
    );
  });
  testWidgets('a correction after a refused write garbles nothing', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('We recieve it now')]);
    final editor = tester.state<SectionEditorState>(
      find.byType(SectionEditor).first,
    );
    editor.focus.requestFocus();
    editor.place((para: 0, offset: 0));
    await tester.pump(const Duration(seconds: 1));
    kit.core
      ..refuseNext = 1
      ..deferReads(.section);
    await type(tester, 'Oh, ');
    await tester.pump(const Duration(seconds: 1));
    editor.place((para: 0, offset: 10));
    await chord(tester, .controlLeft, .enter);
    await tap(tester, find.text('receive'));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    await tester.pump(const Duration(seconds: 3));
    await tester.pumpAndSettle();
    expect(editor.model.paras[0].text, 'We recieve it now');
    await kit.workspace.drain();
    expect(kit.texts.single, 'Oh, We receive it now');
  }, variant: mac);
  testWidgets('Linux sends a marked word with Ctrl+Enter', (tester) async {
    String? sent;
    await pumpApp(
      tester,
      Scaffold(
        body: CommentField(
          hint: 'Comment',
          send: 'Send',
          onSend: (text) {
            sent = text;
            return true;
          },
        ),
      ),
    );
    await typeInto(tester, find.byType(TextField), 'recieve ');
    await chord(tester, .controlLeft, .semicolon);
    await chord(tester, .controlLeft, .enter);
    expect(sent, 'recieve');
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a comment can learn the next misspelling without sending', (
    tester,
  ) async {
    await pumpApp(
      tester,
      Scaffold(
        body: CommentField(
          hint: 'Comment',
          send: 'Send',
          onSend: (_) => fail('sent'),
        ),
      ),
    );
    await typeInto(tester, find.byType(TextField), 'recieve ');
    await chord(tester, .metaLeft, .semicolon);
    await chord(tester, .controlLeft, .enter);
    await tap(tester, find.text('Learn word'));
    expect(learned, ['recieve']);
  }, variant: mac);
  testWidgets('plain Chat keeps chips beside misspellings', (tester) async {
    readPlainMarkdown();
    final chat = await showChat(
      tester,
      chat: ChatSettingsController(const ChatSettings(richTextComposer: false)),
    );
    final key = securedKeyReference(
      'API_KEY',
      '/x/secrets/files/0123456789abcdef0123456789abcdef',
    );
    await chat.type('$key recieve ');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(find.byType(SecuredKeyChip), findsOneWidget);
    expect(checked.single.trim(), 'recieve');
    final field = tester.state<EditableTextState>(
      find.descendant(
        of: find.byKey(const Key('composer')),
        matching: find.byType(EditableText),
      ),
    );
    final shown = field.renderEditable.text! as TextSpan;
    expect(shown.toPlainText(), isNot(contains('never print it')));
    expect(
      shown.children!.any(
        (span) => span.style?.decorationStyle == TextDecorationStyle.wavy,
      ),
      isTrue,
    );
  }, variant: mac);
  testWidgets('Chat corrects prose and skips fenced code', (tester) async {
    readPlainMarkdown();
    final chat = await showChat(tester);
    await chat.type('recieve \n```\ncusto\n```');
    await chord(tester, .metaLeft, .semicolon);
    await chord(tester, .controlLeft, .enter);
    await tap(tester, find.text('receive'));
    expect(chat.draft.text, 'receive \n```\ncusto\n```');
    expect(checked, isNot(contains('custo')));
    await undo(tester);
    expect(chat.draft.text, startsWith('recieve '));
  }, variant: mac);
}
