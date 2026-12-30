import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_text.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'focus_kit.dart';
import 'line_kit.dart';
import 'mac_input.dart';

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
  var joined = 0;
  final left = <int>[];
  final opened = <String>[];
  final reported = <String>[];

  List<String> get texts => [for (final para in model.paras) para.text];

  Future<SectionEditorState> pump(WidgetTester tester) async {
    await tester.pumpWidget(
      sectionApp(
        SectionEditor(
          model: model,
          onBreak: broken.add,
          onJoinAbove: () {
            joined++;
            return true;
          },
          onLeave: left.add,
          onLink: opened.add,
          onReport: reported.add,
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

  testWidgets('⇧→ keeps extending one selection across Paragraphs', (
    tester,
  ) async {
    final section = Section([paragraph('ab'), paragraph('cd')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 1));
    for (var i = 0; i < 3; i++) {
      await tester.sendKeyDownEvent(.shift);
      await tester.sendKeyEvent(.arrowRight);
      await tester.sendKeyUpEvent(.shift);
      final system = MacInput(tester)..hear();
      await system.confirm();
    }
    expect(editor.selection.base, (para: 0, offset: 1));
    expect(editor.selection.extent, (para: 1, offset: 1));
  });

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

  testWidgets('⌘C writes the selection as Markdown with its marks', (
    tester,
  ) async {
    final section = Section([paragraph('bold text')]);
    final editor = await section.pump(tester);
    final copied = <List<BridgeParagraph>>[];
    SectionMarkdown.write = (paragraphs) {
      copied.add(paragraphs);
      return 'markdown';
    };
    final written = <String>[];
    writeClipboard = (text) async => written.add(text);
    editor.select((para: 0, offset: 0), (para: 0, offset: 4));
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.keyB);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.meta);
    await tester.pump();
    expect(written, ['markdown']);
    final run = copied.single.single.runs.single;
    expect((run.text, run.marks.single.kind), ('bold', BridgeMarkKind.bold));
    final read = <(String, bool)>[];
    SectionMarkdown.read = (text, ours) {
      read.add((text, ours));
      return const [];
    };
    SectionMarkdown.pasted('markdown');
    SectionMarkdown.pasted(r'C:\Users');
    expect(read, [('markdown', true), (r'C:\Users', false)]);
    await tester.sendKeyDownEvent(.shiftLeft);
    await chord(tester, .meta, .keyX);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(section.texts, ['bold text']);
  });

  BridgeMark? linkAt(Section section, int offset) =>
      section.model.paras[0].marksAt(offset)[BridgeMarkKind.link];

  testWidgets('hovering a link offers Edit and Copy link', (tester) async {
    final section = Section([
      paragraph(
        'Docs',
        marks: [BridgeMark(kind: .link, url: 'https://a.dev')],
      ),
    ]);
    await section.pump(tester);
    final written = <String>[];
    writeClipboard = (text) async => written.add(text);
    Offset linked() =>
        lineField(tester).rectOf(const TextRange(start: 0, end: 4))!.center;
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(linked());
    await tester.pumpAndSettle();
    expectOne(find.text('https://a.dev'));
    await tap(tester, find.byTooltip('Copy link'));
    expect(written, ['https://a.dev']);
    await mouse.moveTo(linked());
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit'));
    await tester.enterText(find.byKey(const Key('link title')), 'Guide');
    await tester.enterText(
      find.byKey(const Key('link address')),
      'https://b.dev',
    );
    await tap(tester, find.text('Save'));
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0)?.url, 'https://b.dev');
    await mouse.moveTo(linked());
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit'));
    await tap(tester, find.text('Remove link'));
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0), isNull);
    tester.state<SectionEditorState>(find.byType(SectionEditor))
      ..select((para: 0, offset: 0), (para: 0, offset: 5))
      ..paste('https://example.com');
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0)?.url, 'https://example.com');
    await mouse.moveTo(.zero);
    await mouse.moveTo(linked());
    await tester.pumpAndSettle();
    expectOne(find.text('https://example.com'));
    section.model.load([paragraph('Other')]);
    await tester.pump(const Duration(seconds: 1));
    expectNone(find.text('https://example.com'));
    await mouse.removePointer();
  });

  testWidgets('a link left after its Section closed raises no error', (
    tester,
  ) async {
    await Section([linkedDocs('https://a.dev')]).pump(tester);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(
      lineField(tester).rectOf(const TextRange(start: 0, end: 4))!.center,
    );
    await tester.pumpAndSettle();
    final leave = tester.widget<LinkCard>(find.byType(LinkCard)).onExit;
    await tester.pumpWidget(const SizedBox());
    leave();
    await tester.pump(const Duration(seconds: 1));
    expect(tester.takeException(), isNull);
    await mouse.removePointer();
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

  testWidgets('a right click offers Add link… and Clear formatting', (
    tester,
  ) async {
    final section = Section([
      paragraph('bold', marks: [BridgeMark(kind: .bold)]),
    ]);
    final editor = await section.pump(tester);
    editor.selectAll();
    await tester.tapAt(
      tester.getCenter(find.byType(LineText).first),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Add link…'));
    await tap(tester, find.text('Clear formatting'));
    expect(section.model.paras[0].marksAt(0), isEmpty);
  });

  group('toggles and indentation in a Section', () {
    testWidgets(
      'a tail click after a collapsed toggle with an empty hidden paragraph types into a visible top-level paragraph',
      (tester) async {
        final section = Section([
          paragraph('Days', style: .toggle),
          paragraph('', indent: 1),
        ]);
        final editor = await section.pump(tester);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        editor.place(section.model.tail());
        editor.focus.requestFocus();
        await type(tester, 'Next');
        await tester.pump();
        expect(section.texts, ['Days', '', 'Next']);
        expect(section.model.paras.last.indent, 0);
        expect(section.model.hidden.last, isFalse);
        expect(editor.caret, (para: 2, offset: 4));
        expect(
          section.sent.map((edit) => edit.kind),
          contains(BridgeSectionEditKind.append),
        );
      },
    );

    testWidgets(
      'a tail click after a collapsed toggle with hidden text types into a visible top-level paragraph',
      (tester) async {
        final section = Section([
          paragraph('Days', style: .toggle),
          paragraph('Monday', indent: 1),
        ]);
        final editor = await section.pump(tester);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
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
    BridgeParagraph withValue({String after = '', String shown = '1284.5'}) =>
        BridgeParagraph(
          indent: 0,
          id: 'budget',
          style: .paragraph,
          runs: [
            const BridgeRun(text: 'Spent: ', marks: []),
            BridgeRun(
              text: '\u{fffc}',
              marks: [
                BridgeMark(kind: .value, formula: 'SUM(x)', shown: shown),
              ],
            ),
            if (after.isNotEmpty) BridgeRun(text: after, marks: const []),
          ],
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

  testWidgets('⌫ after a folded toggle in a folded toggle opens both', (
    tester,
  ) async {
    final section = Section([
      paragraph('Week', style: .folded),
      paragraph('Days', style: .folded, indent: 1),
      paragraph('Monday', indent: 2),
      paragraph('!'),
    ]);
    final editor = await section.pump(tester);
    editor.select((para: 3, offset: 0));
    await tester.sendKeyEvent(.backspace);
    await tester.pump();
    expect(section.model.hidden, everyElement(isFalse));
  });
}

BridgeParagraph linkedDocs(String url) => paragraph(
  'Docs',
  marks: [BridgeMark(kind: .link, url: url)],
);
