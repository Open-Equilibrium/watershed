import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart' show CalloutKind;
import 'package:liquid/src/shortcuts/keymap.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'page_clipboard.dart';
import 'focus_kit.dart';
import 'line_kit.dart';
import 'mac_input.dart';
import 'steps_kit.dart';

BridgeParagraph paragraph(
  String text, {
  BridgeTextStyle style = .paragraph,
  List<BridgeMark> marks = const [],
  int indent = 0,
}) => BridgeParagraph(
  id: text,
  style: style,
  indent: indent,
  runs: [BridgeRun(text: text, marks: marks)],
);

Widget sectionApp(Widget? body) => MaterialApp(
  theme: liquidTheme(.light),
  home: Scaffold(body: body),
);

class Section(List<BridgeParagraph> paragraphs) {
  this {
    model = SectionModel(
      paragraphs,
      send: (edits) {
        sends++;
        sent.addAll(edits);
      },
    );
  }

  late final SectionModel model;
  final sent = <BridgeSectionEdit>[];
  var sends = 0;
  final broken = <int>[];
  final left = <int>[];
  final opened = <String>[];
  final reported = <String>[];

  List<String> get texts => [for (final para in model.paras) para.text];

  Future<SectionEditorState> pump(
    WidgetTester tester, [
    ShortcutSettings? shortcuts,
  ]) async {
    await tester.pumpWidget(
      sectionApp(
        Keymap(
          notifier: ValueNotifier(shortcuts ?? .standard()),
          child: SectionEditor(
            model: model,
            onBreak: broken.add,
            onJoinAbove: () => true,
            onLeave: left.add,
            onLink: opened.add,
            onReport: reported.add,
          ),
        ),
      ),
    );
    final editor = tester.state<SectionEditorState>(find.byType(SectionEditor));
    editor.focus.requestFocus();
    await tester.pump();
    return editor;
  }
}

Future<void> type(WidgetTester tester, String text) =>
    (macOf(tester)..hear()).type(text);

void main() {
  testWidgets(
    'a remote edit during composition keeps the composed text whole',
    (tester) async {
      final section = Section([paragraph('Text ')]);
      final editor = await section.pump(tester);
      editor.select((para: 0, offset: 5));
      final system = MacInput(tester)..hear();
      await system.compose('にほんご');
      await tester.pump();
      section.model.load([paragraph('Remote Text ')]);
      await tester.pump();
      system.hear();
      await system.compose('日本語');
      await system.confirm();
      await tester.pump();
      expect(section.texts, ['Remote Text 日本語']);
    },
  );

  testWidgets('typed Markdown sets a style or a mark', (tester) async {
    final section = Section([paragraph('')]);
    await section.pump(tester);
    await type(tester, '#');
    await type(tester, ' ');
    expect(section.model.paras[0].style, BridgeTextStyle.heading1);
    expect(section.texts, ['']);
    for (final char in 'a **big** day'.split('')) {
      await type(tester, char);
    }
    expect(section.texts, ['a big day']);
    final bold = section.model.paras[0].marksAt(2);
    expect(bold.keys, [BridgeMarkKind.bold]);
    expect(section.model.paras[0].marksAt(6), isEmpty);
  });

  testWidgets('Clear formatting runs on the key chosen for it', (tester) async {
    const bold = BridgeMark(kind: .bold);
    final section = Section([
      paragraph('bold', marks: const [bold]),
    ]);
    const chosen = Keys(.f7);
    final editor = await section.pump(
      tester,
      ShortcutSettings.standard().change(.clearFormatting, chosen),
    );
    editor.select((para: 0, offset: 0), (para: 0, offset: 4));
    await chord(tester, .metaLeft, .backslash);
    expect(section.model.paras[0].marksAt(2), isNotEmpty);
    await key(tester, .f7);
    expect(section.model.paras[0].marksAt(2), isEmpty);
  });

  testWidgets('⌘C shares visible text and keeps marks for Page paste', (
    tester,
  ) async {
    final section = Section([paragraph('bold text')]);
    final editor = await section.pump(tester);
    final copied = <List<BridgeParagraph>>[];
    SectionMarkdown.write = (paragraphs) {
      copied.add(paragraphs);
      return ('markdown', 'markdown');
    };
    final written = <String>[];
    pageClipboard((value) => written.add(value.text!));
    editor.select((para: 0, offset: 0), (para: 0, offset: 4));
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.keyB);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.meta);
    await tester.pump();
    expect(written, ['bold']);
    final run = copied.single.single.runs.single;
    expect((run.text, run.marks.single.kind), ('bold', BridgeMarkKind.bold));
    expect(SectionMarkdown.checked(await readClipboard())?.own, 'markdown');
    expect(SectionMarkdown.checked(const Pasted(text: 'bold')), isNull);
    await tester.sendKeyDownEvent(.shiftLeft);
    await chord(tester, .meta, .keyX);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(section.texts, ['bold text']);
    final read = <(String, bool)>[];
    SectionMarkdown.read = (text, ours) {
      read.add((text, ours));
      return const [];
    };
    editor.place(section.model.end(0));
    editor.paste(r'C:\Users');
    expect(read, [(r'C:\Users', false)]);
  });

  testWidgets('a click on a checkbox while text is composed stores that text '
      'first and ends the composition', (tester) async {
    final section = Section([paragraph('Plan'), paragraph('Do', style: .todo)]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    final mac = macOf(tester)..hear();
    await mac.compose('に');
    await mac.compose('にほ');
    await tester.pump();
    expect(section.sent, isEmpty);
    await tester.tapAt(
      lineField(tester).rectOf(const TextRange(start: 7, end: 9))!.centerLeft -
          const Offset(16, 0),
    );
    await tester.pump();
    expect(section.model.paras[1].style, BridgeTextStyle.done);
    expect(
      [for (final edit in section.sent) (edit.kind, edit.at, edit.text)],
      [
        (BridgeSectionEditKind.insert, 5, 'にほ'),
        (BridgeSectionEditKind.style, 7, ''),
      ],
    );
    expect(section.model.field.value.composing.isValid, isFalse);
    mac.hear();
    expect(mac.composing, isFalse);
    await mac.type('!');
    expect(section.texts, ['Planにほ!', 'Do']);
  });

  testWidgets('a cancelled composition stores nothing', (tester) async {
    final section = Section([paragraph('Plan')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    final mac = macOf(tester)..hear();
    await mac.compose('に');
    await mac.compose('');
    await mac.confirm();
    await tester.pump();
    editor.focus.unfocus();
    await tester.pump();
    expect(section.texts, ['Plan']);
    expect(section.sends, 0);
  });

  testWidgets('a callout is written as on GitHub, changes its kind by icon and '
      'keyboard, and ends with ⏎ or ⌫', (tester) async {
    final semantics = tester.ensureSemantics();
    final section = Section([paragraph('')]);
    final editor = await section.pump(tester);
    for (final char in '> [!Tip]Ask first'.split('')) {
      await type(tester, char);
    }
    List<CalloutKind?> kinds() => [
      for (final para in section.model.paras) para.callout?.kind,
    ];
    await tester.sendKeyEvent(.enter);
    await type(tester, '- ');
    await type(tester, 'then act');
    expect(section.texts, ['Ask first', 'then act']);
    expect(kinds(), [CalloutKind.tip, CalloutKind.tip]);
    await tester.pump();
    final icon = find.bySemanticsLabel('Tip, change kind');
    expectOne(icon);
    await tap(tester, icon);
    await tap(tester, find.text('Warning'));
    expect(kinds(), [CalloutKind.warning, CalloutKind.warning]);
    expectOne(find.bySemanticsLabel('Warning, change kind'));

    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.f10);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
    for (final key in <LogicalKeyboardKey>[
      .end,
      .arrowRight,
      .arrowDown,
      .enter,
    ]) {
      await tester.sendKeyEvent(key);
      await tester.pumpAndSettle();
    }
    expect(kinds(), [CalloutKind.tip, CalloutKind.tip]);

    for (var i = 0; i < 3; i++) {
      await tester.sendKeyEvent(.enter);
    }
    await type(tester, 'After');
    expect(section.texts, ['Ask first', 'then act', 'After']);
    expect(kinds(), [CalloutKind.tip, CalloutKind.tip, null]);
    editor.select((para: 0, offset: 0));
    await tester.sendKeyEvent(.backspace);
    expect(section.texts, ['Ask first', 'then act', 'After']);
    expect(kinds(), [null, null, null]);
    expect(section.model.paras[1].style, BridgeTextStyle.bullet);
    semantics.dispose();
  });

  test('choosing the current callout kind sends no edit', () {
    final section = Section([paragraph('One')]);
    section.model.callOut(0);
    final before = section.sends;
    section.model.turnCallout(0, .note);
    expect(section.sends, before);
  });

  testWidgets('a whole callout is copied and pasted as a new one, a part of it '
      'as plain text', (tester) async {
    const note = BridgeCallout(kind: .note, id: 'a');
    final section = Section([
      for (final text in ['One', 'Two'])
        BridgeParagraph(
          id: text,
          style: .paragraph,
          indent: 0,
          callout: note,
          runs: [BridgeRun(text: text, marks: const [])],
        ),
      paragraph(''),
    ]);
    final editor = await section.pump(tester);
    var copied = <BridgeParagraph>[];
    SectionMarkdown.write = (paragraphs) {
      copied = paragraphs;
      return ('copied', 'copied');
    };
    SectionMarkdown.read = (_, _) => <BridgePasted>[
      for (final paragraph in copied)
        BridgePasted(
          kind: .paragraph,
          paragraph: paragraph,
          text: '',
          language: '',
          closed: true,
        ),
    ];
    pageClipboard((_) {});
    Future<void> copy(Pos from, Pos to) async {
      editor.select(from, to);
      await chord(tester, .meta, .keyC);
      await tester.pump();
    }

    await copy((para: 0, offset: 1), (para: 1, offset: 3));
    expect(copied.map((paragraph) => paragraph.callout), [null, null]);
    await copy((para: 0, offset: 0), (para: 1, offset: 3));
    expect(copied.map((paragraph) => paragraph.callout), [note, note]);
    editor.select((para: 2, offset: 0));
    await chord(tester, .meta, .keyV);
    final [_, _, third, fourth] = section.model.paras;
    expect((third.text, fourth.text), ('One', 'Two'));
    expect(third.callout?.kind, CalloutKind.note);
    expect(third.callout?.id, isNot('a'));
    expect(fourth.callout, third.callout);
  });

  group('toggles and indentation in a Section', () {
    testWidgets('Enter leaves a nested list one level at a time', (
      tester,
    ) async {
      final section = Section([
        paragraph('Parent', style: .bullet),
        paragraph('', style: .bullet, indent: 1),
      ]);
      final editor = await section.pump(tester);
      editor.place(section.model.tail());
      await tester.sendKeyEvent(.enter);
      final item = section.model.paras.last;
      expect((item.style, item.indent), (BridgeTextStyle.bullet, 0));
      await tester.sendKeyEvent(.enter);
      await type(tester, 'After');
      expect(section.texts, ['Parent', 'After']);
      expect(section.model.paras.last.style, BridgeTextStyle.paragraph);
      expect(section.model.paras.last.indent, 0);
    });

    testWidgets(
      'a tail click after a collapsed toggle with hidden text types into a visible top-level paragraph',
      (tester) async {
        final section = Section([
          paragraph('Days', style: .toggle),
          paragraph('Monday', indent: 1),
        ]);
        final editor = await section.pump(tester);
        await tapAndPump(tester, find.byKey(const Key('toggle')));
        editor.place(section.model.tail());
        editor.focus.requestFocus();
        await type(tester, 'Next');
        await tester.pump();
        expect(section.texts, ['Days', 'Monday', 'Next']);
        expect(section.model.paras.last.indent, 0);
        expect(section.model.hidden.last, isFalse);
        expect(editor.caret, (para: 2, offset: 4));
      },
    );
  });

  group('a formula value in a Section', () {
    BridgeParagraph withValue({String before = 'Spent: ', String after = ''}) =>
        BridgeParagraph(
          indent: 0,
          id: 'budget',
          style: .paragraph,
          runs: [
            BridgeRun(text: before, marks: const []),
            BridgeRun(
              text: '\u{fffc}',
              marks: [
                BridgeMark(kind: .value, formula: 'SUM(x)', shown: '1284.5'),
              ],
            ),
            if (after.isNotEmpty) BridgeRun(text: after, marks: const []),
          ],
        );

    testWidgets('only a selection disambiguates equal spoken values', (
      tester,
    ) async {
      const prefix = 'Spent: ';
      const literal = '1284.5 / ';
      final section = Section([withValue(before: '$prefix$literal')]);
      await section.pump(tester);
      final field = find.semantics.byLabel('Text');
      Future<void> shorten() async {
        tester.semantics.performAction(
          field,
          .setText,
          args: '${prefix}1284.5',
        );
        await tester.pump();
      }

      await shorten();
      expect(section.sent, isEmpty);
      tester.semantics.performAction(
        field,
        .setSelection,
        args: {'base': prefix.length, 'extent': prefix.length + literal.length},
      );
      await tester.pump();
      await shorten();
      expect(section.texts, ['Spent: \uFFFC']);
      expect(section.model.valueAt((para: 0, offset: 7))?.formula, 'SUM(x)');
    });

    testWidgets('speech edits preserve labels and live formulas', (
      tester,
    ) async {
      final section = Section([
        paragraph('Total', style: .heading2),
        withValue(after: ' now'),
      ]);
      await section.pump(tester);
      final field = find.semantics.byLabel('Text');
      final value = field.evaluate().single.value;
      for (final text in [
        value.replaceFirst('1284', '1294'),
        value.replaceRange(1, 1, '!'),
      ]) {
        tester.semantics.performAction(field, .setText, args: text);
        await tester.pump();
        expect(section.sent, isEmpty);
      }
      tester.semantics.performAction(field, .setText, args: '$value!');
      await tester.pump();
      expect(section.texts, ['Total', 'Spent: \uFFFC now!']);
      expect(section.model.valueAt((para: 1, offset: 7))?.formula, 'SUM(x)');
    });

    testWidgets(
      'Section speech expands inline objects and maps selection both ways',
      (tester) async {
        final section = Section([
          withValue(after: ' now'),
          paragraph(
            '\uFFFC',
            style: .heading2,
            marks: [BridgeMark(kind: .mention, url: 'page:p', shown: 'Budget')],
          ),
        ]);
        final editor = await section.pump(tester);
        editor.select((para: 0, offset: 7), (para: 1, offset: 1));
        await tester.pump();
        final field = find.semantics.byLabel('Text');
        final node = field.evaluate().single;
        expect(node.value, isNot(contains('\uFFFC')));
        expect(node.value, contains('1284.5'));
        expect(node.value.toLowerCase(), contains('heading'));
        expect(node.value, contains('Budget'));
        expect(
          node.textSelection!.textInside(node.value),
          startsWith('1284.5'),
        );
        expect(node.textSelection!.extentOffset, node.value.length);
        final end = node.value.indexOf('1284.5') + 6;
        tester.semantics.performAction(
          field,
          .setSelection,
          args: {'base': end, 'extent': end},
        );
        expect(editor.caret, (para: 0, offset: 8));
      },
    );

    testWidgets('arrows step over a value, and ⌫ or ⌦ delete it whole', (
      tester,
    ) async {
      final section = Section([withValue(after: ' now')]);
      final editor = await section.pump(tester);
      editor.select((para: 0, offset: 7));
      await tester.sendKeyEvent(.arrowRight);
      expect(editor.caret, (para: 0, offset: 8), reason: 'over the value');
      await tester.sendKeyEvent(.arrowLeft);
      expect(editor.caret, (para: 0, offset: 7), reason: 'back over it');

      editor.select((para: 0, offset: 8));
      await tester.sendKeyEvent(.backspace);
      expect(section.texts, ['Spent:  now']);
      expect(section.sent.single.kind, BridgeSectionEditKind.splice);
      expect(
        (section.sent.single.at, section.sent.single.end),
        (8, 9),
        reason: 'flat offsets count the paragraph marker',
      );
    });

    testWidgets('clearing the formatting keeps the value', (tester) async {
      final section = Section([withValue(after: ' now')]);
      final editor = await section.pump(tester);
      editor
        ..selectAll()
        ..toggle(.bold)
        ..clearMarks();
      final para = section.model.paras.single;
      expect(
        [
          for (final run in para.slice(0, para.text.length).runs)
            for (final mark in run.marks) mark.kind,
        ],
        [BridgeMarkKind.value],
      );
    });
  });

  testWidgets('a cut stores the text still composed', (tester) async {
    final section = Section([paragraph('Plan'), paragraph('Do')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    await (macOf(tester)..hear()).compose('に');
    section.model.cut(1);
    await tester.pump();
    expect(section.sent.single.text, 'に');
  });
}
