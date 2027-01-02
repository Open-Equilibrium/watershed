import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/menu.dart' show Menu, MenuHeading;
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart' show BridgeField;
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/page_outline.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section_block.dart';

import 'page_clipboard.dart';
import 'core_kit.dart';
import 'focus_kit.dart';
import 'mac_input.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<void> showAt(WidgetTester tester, String text, int offset) async {
    await kit.show(tester, [TextPart(text)]);
    await place(tester, 0, (para: 0, offset: offset));
  }

  void elsewhere(BridgeSectionEdit edit) => kit.change(
    mutation(
      .editSection,
      page: kit.page,
      block: kit.blockAt(0),
      edits: [edit],
    ),
  );

  int outlineReads() => kit.core.asked.where((q) => q.kind == .outline).length;

  Finder outlineDashes() => find.byWidgetPredicate(
    (widget) => '${widget.key}'.contains('outline dash'),
  );

  Future<void> outlined(WidgetTester tester) async {
    await tester.pumpAndSettle();
    await tester.pump(readBackPause);
    await tester.pumpAndSettle();
  }

  List<List<String>> sections() => kit.core.sectionsOf(kit.page);

  testWidgets('pending first words survive leaving the Page', (tester) async {
    await kit.show(tester, const []);
    await place(tester, 0, (para: 0, offset: 0));
    final gate = kit.core.gate = Completer<void>();
    await typeIn(tester, 'First');
    expect(sections(), isEmpty);
    final block = tester.state<SectionBlockState>(find.byType(SectionBlock));
    await tester.pumpWidget(const SizedBox());
    expect(block.mounted, isFalse);
    await letArrive(tester, gate);
    expect(sections().single.single, 'First');
  });

  testWidgets('pending Backspace removes only my letter', (tester) async {
    await showAt(tester, 'Plan', 4);
    final gate = kit.core.ackGate = Completer<void>();
    await typeIn(tester, 's');
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await key(tester, .backspace);
    await letArrive(tester, gate);
    expect(sections().single.single, 'Our Plan');
  });

  testWidgets('pending deletion follows an edit before storage runs', (
    tester,
  ) async {
    await showAt(tester, 'Plans', 5);
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .backspace);
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await letArrive(tester, gate);
    expect(sections().single.single, 'Our Plan');
  });

  testWidgets(
    'the first quit reports both held text and a field that does not fit',
    (tester) async {
      await showAt(tester, 'Plan', 4);
      kit.core.refuseKinds = {.editSection};
      await typeIn(tester, 's');
      kit.workspace.finishing.addFitting(() => false);
      String? warning;
      kit.workspace.notify = (_, text, {undo, open, openLabel, until}) =>
          warning = text;
      expect(await kit.workspace.mayClose(() {}), isFalse);
      expect(warning, allOf(contains('text'), contains('does not fit')));
    },
  );

  testWidgets('pending edits retry after closing the Page', (tester) async {
    await showAt(tester, 'Plan', 4);
    kit.core.refuseKinds = {.editSection};
    await typeIn(tester, 's');
    expect(await kit.workspace.mayClose(() {}), isFalse);
    expect(editorOf(tester, 0).model.field.text, 'Plans');
    kit.core.refuseKinds = {};
    await tester.pumpWidget(const SizedBox());
    await kit.workspace.drain();
    expect(sections().single.single, 'Plans');
  });

  testWidgets('pending Code deletion follows the text', (tester) async {
    await kit.show(tester, const [CodePart('Plans')]);
    final code = find.byKey(const Key('code'));
    await tapAndPump(tester, code);
    codeIn(tester, code).selection = const .collapsed(offset: 5);
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .backspace);
    kit.change(
      mutation(.editText, page: kit.page, block: kit.blockAt(0), text: 'Our '),
    );
    await letArrive(tester, gate);
    expect(kit.codeText(kit.blockAt(0)), 'Our Plan');
  });

  testWidgets('pending Code paste leaves a later selection alone', (
    tester,
  ) async {
    await kit.show(tester, const [CodePart('red blue')]);
    final code = find.byKey(const Key('code'));
    await tapAndPump(tester, code);
    final text = codeIn(tester, code);
    text.selection = const TextSelection(baseOffset: 0, extentOffset: 3);
    final gate = Completer<void>();
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method != 'Clipboard.getData') return null;
        await gate.future;
        return {'text': 'X'};
      },
    );
    final pasted = linesIn(tester, code).paste(.keyboard);
    text.selection = const TextSelection(baseOffset: 4, extentOffset: 8);
    await letArrive(tester, gate);
    await pasted;
    expect(kit.codeText(kit.blockAt(0)), 'red blue');
  });

  testWidgets('pending edits from two views keep both positions', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plans')]);
    final views = PageViews(kit.workspace, kit.page);
    addTearDown(views.dispose);
    final view = kit.views.single;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: Column(
            children: [
              for (var i = 0; i < 2; i++)
                SectionBlock(views: views, view: view, index: i),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final gate = kit.core.gate = Completer<void>();
    await place(tester, 0, (para: 0, offset: 0));
    await typeIn(tester, 'Our ');
    await place(tester, 1, (para: 0, offset: 5));
    await key(tester, .backspace);
    await letArrive(tester, gate);
    expect(sections().single.single, 'Our Plan');
  });

  testWidgets('pending words survive refusal and the next save', (
    tester,
  ) async {
    await showAt(tester, 'Plan', 4);
    final gate = kit.core.gate = Completer<void>();
    kit.core.refuseNext = 1;
    await typeIn(tester, 's');
    await typeIn(tester, ' today');
    await letArrive(tester, gate);
    expect(editorOf(tester, 0).model.paras.single.text, 'Plans today');
    await typeIn(tester, '!');
    expect(sections().single.single, 'Plans today!');
  });

  testWidgets('pending split never removes a different paragraph', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\n---\nIdeas')]);
    await place(tester, 0, (para: 1, offset: 3));
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .enter);
    elsewhere(edit(.split, at: 1));
    elsewhere(edit(.insert, at: 1, text: 'Mine'));
    await letArrive(tester, gate);
    expect(kit.texts, containsAllInOrder(['Mine', 'Plan', 'Ideas']));
  });

  testWidgets('pending join carries typing to the join point', (tester) async {
    await kit.show(tester, const [TextPart('Plan'), TextPart('Ideas')]);
    await place(tester, 1, (para: 0, offset: 0));
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .backspace);
    await typeIn(tester, 'New ');
    await letArrive(tester, gate);
    expect(sections().single, ['Plan', 'New Ideas']);
    expect(editorOf(tester, 0).caret, (para: 1, offset: 4));
  });

  for (final enter in [false, true]) {
    testWidgets('a typed address links until Undo (Enter: $enter)', (
      tester,
    ) async {
      const url = 'https://example.org/a';
      await showAt(tester, 'See ', 4);
      await typeIn(tester, url);
      if (enter) {
        await key(tester, .enter);
      } else {
        await typeIn(tester, ' ');
      }
      Para first() => editorOf(tester, 0).model.paras.first;
      expect(first().marksAt(4)[BridgeMarkKind.link]?.url, url);
      expect(first().marksAt(4 + url.length)[BridgeMarkKind.link], isNull);
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(first().marksAt(4)[BridgeMarkKind.link], isNull);
      expect(first().text, startsWith('See $url'));
    });
  }

  testWidgets('pending typing precedes Undo and Redo', (tester) async {
    await showAt(tester, 'xy', 1);
    final gate = kit.core.ackGate = Completer<void>();
    await typeIn(tester, 'A');
    await typeIn(tester, 'B');
    final undo = kit.workspace.undo();
    await letArrive(tester, gate);
    await undo;
    expect(sections().single.single, 'xy');
    await kit.workspace.redo();
    expect(sections().single.single, 'xABy');
  });

  Future<void> writeInGoneSection(WidgetTester tester) async {
    await kit.show(tester, const [TextPart('Plan'), CodePart('x')]);
    await place(tester, 0, (para: 0, offset: 4));
    final gate = kit.core.gate = Completer<void>();
    await typeIn(tester, 's');
    kit.change(mutation(.removeView, page: kit.page, view: kit.views[0].id));
    kit.core.gate = null;
    await letArrive(tester, gate);
  }

  testWidgets('words for a gone Section hold Liquid open only once', (
    tester,
  ) async {
    await writeInGoneSection(tester);
    expect(await kit.workspace.mayClose(() {}), isFalse);
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('words for a gone Section leave Undo working', (tester) async {
    await writeInGoneSection(tester);
    await kit.workspace.undo();
    expect(kit.workspace.revised, 1);
  });

  testWidgets('a file that is too large does not stop later words', (
    tester,
  ) async {
    await showAt(tester, 'Plan', 4);
    final (read, size) = (readClipboard, MediaPlatform.fileSize);
    addTearDown(() {
      readClipboard = read;
      MediaPlatform.fileSize = size;
    });
    MediaPlatform.fileSize = (_) async => maxAttachment + 1;
    readClipboard = () async => Pasted(files: const ['film.mov']);
    await chord(tester, .meta, .keyV);
    await tester.pumpAndSettle();
    await typeIn(tester, 's');
    expect(kit.workspace.input, isNull);
    expect(sections().expand((lines) => lines).join(), contains('s'));
  });

  testWidgets('refused Code is not doubled by the accent after it', (
    tester,
  ) async {
    await kit.show(tester, const [CodePart('Plan')]);
    final code = find.byKey(const Key('code'));
    await tapAndPump(tester, code);
    codeIn(tester, code).selection = const .collapsed(offset: 4);
    await tester.pump();
    final gate = kit.core.gate = Completer<void>();
    kit.core.refuseNext = 1;
    Future<void> input(String text, [TextRange composing = .empty]) async {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: text,
          selection: .collapsed(offset: text.length),
          composing: composing,
        ),
      );
      await tester.pump();
    }

    await input('Plans');
    await input('Plans´', const TextRange(start: 5, end: 6));
    await letArrive(tester, gate);
    await input(codeIn(tester, code).text.replaceAll('´', 'é'));
    await tester.pumpAndSettle();
    await kit.workspace.mayClose(() {});
    expect(kit.codeText(kit.blockAt(0)), 'Plansé');
  });

  testWidgets('Code typed and taken back while saving is no fault', (
    tester,
  ) async {
    await kit.show(tester, const [CodePart('Plan')]);
    final code = find.byKey(const Key('code'));
    await tapAndPump(tester, code);
    final gate = kit.core.gate = Completer<void>();
    for (final typed in ['Plans', 'Plansx', 'Plans']) {
      codeIn(tester, code).value = TextEditingValue(
        text: typed,
        selection: .collapsed(offset: typed.length),
      );
      if (typed == 'Plans') await tester.pump();
    }
    await letArrive(tester, gate);
    expect(kit.workspace.heldText, isEmpty);
    expect(kit.codeText(kit.blockAt(0)), 'Plans');
  });

  testWidgets('words over a selection that changed are saved beside it', (
    tester,
  ) async {
    await showAt(tester, 'red blue', 0);
    editorOf(tester, 0).select((para: 0, offset: 0), (para: 0, offset: 3));
    final gate = kit.core.gate = Completer<void>();
    await typeIn(tester, 'Green');
    elsewhere(edit(.splice, at: 2, end: 3, text: 'a'));
    await letArrive(tester, gate);
    expect(sections().single.single, 'Greenrad blue');
    expect(kit.workspace.heldText, isEmpty);
  });

  testWidgets('Section speech tells a keyboard tick and reflects its state', (
    tester,
  ) async {
    await showAt(tester, 'Plan', 0);
    editorOf(tester, 0).model.restyle(0, .todo);
    await tester.pump();
    String line() => find.semantics.byLabel('Text').evaluate().single.value;
    final before = line();
    final heard = heardAnnouncements();
    await chord(tester, .meta, .enter);
    await tester.pump();
    expect(line(), isNot(before));
    expect(heard, isNotEmpty);
  });

  testWidgets('a pending to-do stays on its line', (tester) async {
    await showAt(tester, 'Plan\nIdeas', 0);
    final gate = kit.core.gate = Completer<void>();
    editorOf(tester, 0).model.restyle(1, .todo);
    elsewhere(edit(.split, at: 5));
    elsewhere(edit(.insert, at: 6, text: 'Mine'));
    await letArrive(tester, gate);
    expect(editorOf(tester, 0).model.paras.last.style, BridgeTextStyle.todo);
  });

  for (final cut in [true, false]) {
    testWidgets('pending ${cut ? "cut" : "paste"} respects later input', (
      tester,
    ) async {
      await showAt(tester, 'red blue', 0);
      final editor = editorOf(tester, 0);
      editor.select((para: 0, offset: 0), (para: 0, offset: 3));
      final gate = Completer<void>();
      pageClipboard((_) {});
      readClipboard = () => gate.future.then((_) => Pasted(text: 'X'));
      await chord(tester, .meta, cut ? .keyX : .keyV);
      if (cut) {
        editor.select((para: 0, offset: 4), (para: 0, offset: 8));
      } else {
        await typeIn(tester, 'Q');
      }
      await letArrive(tester, gate);
      expect(sections().single.single, cut ? 'red blue' : 'Q blue');
    });
  }

  testWidgets('mention boundaries leave ordinary prose intact', (tester) async {
    await showAt(tester, 'meet ', 5);
    for (final word in ['@ school', '@today.', 'https://a.org/b,@today']) {
      await typeIn(tester, word);
      await key(tester, .enter);
    }
    expect(sections().single, [
      'meet @ school',
      '@today.',
      'https://a.org/b,@today',
      '',
    ]);
    await typeIn(tester, '(@today');
    await key(tester, .enter);
    expect(sections().single.last, '(\uFFFC');
  });

  testWidgets('a typed day after punctuation becomes a date', (tester) async {
    await showAt(tester, 'Plan.', 5);
    await typeIn(tester, '@3.1.2027');
    await key(tester, .enter);
    expect(sections().single.single, 'Plan.\uFFFC');
  });

  testWidgets('a callout consumes one separator', (tester) async {
    await showAt(tester, '', 0);
    for (final part in ['> ', '[!tip]', ' ', ' text']) {
      await typeIn(tester, part);
    }
    expect(sections().single.single, ' text');
  });

  Future<String> transfer(WidgetTester tester, {bool blocks = false}) async {
    var clip = '';
    pageClipboard((value) => clip = value.text!);
    await chord(tester, .meta, blocks ? .keyC : .keyX);
    return clip;
  }

  for (final blocks in [false, true]) {
    testWidgets(
      'a mention survives ${blocks ? "Block copy" : "text cut"} and paste',
      (tester) async {
        await kit.show(tester, const [
          TextPart('Due '),
          CodePart('x'),
          TextPart('Later'),
        ]);
        await place(tester, 0, (para: 0, offset: 4));
        await typeIn(tester, '@2027-01-01');
        await key(tester, .enter);
        final editor = editorOf(tester, 0);
        if (blocks) {
          await chord(tester, .shiftLeft, .arrowDown);
        } else {
          editor.select((para: 0, offset: 0), editor.caret);
        }
        final clip = await transfer(tester, blocks: blocks);
        expect(clip, startsWith('Due 2027-01-01'));
        if (blocks) {
          await key(tester, .escape);
        } else {
          expect(kit.texts, isNot(contains('Due \uFFFC')));
        }
        final destination = blocks ? 1 : 0;
        await place(tester, destination, (para: 0, offset: 0));
        await chord(tester, .meta, .keyV);
        expect(
          editorOf(
            tester,
            destination,
          ).model.paras.first.marksAt(4)[BridgeMarkKind.mention]?.url,
          'date:2027-01-01',
        );
      },
    );
  }

  testWidgets('a day in Page text is chosen by keyboard', (tester) async {
    await showAt(tester, 'Due ', 4);
    await typeIn(tester, '@next fri');
    expectOne(find.text('Next Friday'));
    await key(tester, .tab);
    expect(sections().single.single, 'Due \uFFFC');
    await key(tester, .backspace);
    expect(sections().single.single, 'Due ');
    await typeIn(tester, '@');
    await key(tester, .escape);
    await typeIn(tester, 'today');
    expectNone(find.text('Choose a day…'));
    await key(tester, .enter);
    expect(sections().single, ['Due @today', '']);
  });

  testWidgets(
    'the day picker replaces the typed word and reopens at the caret',
    (tester) async {
      await showAt(tester, 'On ', 3);
      await typeIn(tester, '@');
      await key(tester, .arrowDown);
      await key(tester, .arrowDown);
      await key(tester, .enter);
      final picker = find.byType(DatePicker);
      expectOne(picker);
      await key(tester, .arrowDown);
      await key(tester, .enter);
      expect(sections().single.single, 'On \uFFFC');
      await chord(tester, .control, .enter);
      expectOne(find.text('Change date…'));
      await key(tester, .arrowDown);
      await key(tester, .enter);
      expectOne(picker);
      await tap(tester, inside(picker, find.text('Clear')));
      expect(sections().single.single, 'On ');
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets('a Page mention follows a rename and a deletion', (tester) async {
    await showAt(tester, 'See ', 4);
    final state = kit.workspace;
    final area = state.open.value!.area;
    await state.apply(mutation(.createPage, area: area, text: 'Price list'));
    await state.readPages(area);
    final page = state
        .pages(area)
        .value
        .firstWhere((p) => p.title == 'Price list')
        .id;
    await typeIn(tester, '@price li');
    await key(tester, .enter);
    expect(sections().single.single, 'See \uFFFC');
    await state.apply(mutation(.renamePage, page: page, text: 'Costs'));
    await tester.pumpAndSettle();
    expectOne(
      find.descendant(
        of: find.byType(SectionBlock),
        matching: find.text('Costs'),
      ),
    );
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 0), editor.caret);
    expect((await transfer(tester)).trim(), 'See Costs');
    await chord(tester, .meta, .keyV);
    expect(
      editor.model.paras.first.marksAt(4)[BridgeMarkKind.mention]?.url,
      'page:$page',
    );
    await state.apply(mutation(.deletePage, page: page));
    await tester.pumpAndSettle();
    expectOne(find.text('Deleted Page'));
  });

  testWidgets('the Page outline crosses a Table by keyboard', (tester) async {
    await kit.show(tester, [
      const TextPart('Plan\nDays'),
      TablePart(expenses),
      const TextPart('Food'),
    ]);
    editorOf(tester, 0).model.restyle(0, .heading1);
    editorOf(tester, 0).model.restyle(1, .heading2);
    editorOf(tester, 1).model.restyle(0, .heading3);
    await outlined(tester);
    expect(outlineDashes(), findsNWidgets(3));
    await place(tester, 0, (para: 0, offset: 2));
    Future<void> open() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await chord(tester, .shift, .keyO);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    }

    await open();
    expectOne(find.bySemanticsLabel('Heading level 3, Food'));
    await key(tester, .escape);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 2));
    await open();
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);

    final food = find.bySemanticsLabel('Heading level 3, Food');
    await tap(tester, inside(find.byType(Sidebar), find.text('Untitled')));
    await open();
    expectOne(food);
    await key(tester, .escape);
    expectNone(food);
    final dashes = Focus.of(tester.element(outlineDashes().first)).parent!;
    dashes.requestFocus();
    await tester.pumpAndSettle();
    expectOne(food);
    await key(tester, .escape);
    expectNone(food);
    expect(dashes.hasPrimaryFocus, isTrue);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('on a narrow Page the menu and search reach a folded heading', (
    tester,
  ) async {
    await kit.show(tester, const [
      TextPart('Plan\nDays\nHidden\nRefunds\nEnd'),
    ]);
    final editor = editorOf(tester, 0);
    final model = editor.model;
    model.restyle(0, .heading1);
    model.restyle(1, .heading2);
    model.restyle(2, .folded);
    model.indentTo(3, 1);
    model.restyle(3, .heading3);
    await tester.binding.setSurfaceSize(const Size(850, 700));
    await outlined(tester);
    expectNone(outlineDashes());
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.text('Outline'));
    await tap(tester, find.text('Refunds'));
    expect(model.hidden[3], isFalse);
    expect(editor.caret, (para: 3, offset: 0));
    elsewhere(edit(.splice, at: 6, text: 'New '));
    await outlined(tester);
    await chord(tester, .metaLeft, .keyK);
    final bar = find.byKey(const Key('command center'));
    await typeInto(tester, inside(bar, find.byType(TextField)), 'day');
    await tester.pumpAndSettle();
    await tap(tester, inside(bar, find.text('New Days')).first);
    expect(editor.caret, (para: 1, offset: 0));
  });

  testWidgets(
    'only top headings get dashes past thirty, and search reaches the last Section',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan', .heading1),
        for (var i = 0; i < 100; i++) TextPart('Day $i', .heading2),
        const TextPart('Afterword', .heading3),
      ]);
      final blocks = kit.core.followed.where((one) => one.kind == .block);
      expect(blocks.length, lessThan(50));
      expectOne(outlineDashes());
      final edge = tester.getCenter(outlineDashes());
      await chord(tester, .metaLeft, .keyK);
      final bar = find.byKey(const Key('command center'));
      await typeInto(tester, inside(bar, find.byType(TextField)), 'afterw');
      await tester.pumpAndSettle();
      expectOne(inside(bar, find.text('Heading')));
      await key(tester, .enter);
      final focused = tester
          .stateList<SectionEditorState>(find.byType(SectionEditor))
          .singleWhere((editor) => editor.focus.hasFocus);
      expect(focused.model.paras.single.text, 'Afterword');
      expect(tester.getCenter(outlineDashes()), edge);
    },
  );

  testWidgets('growth above the viewport keeps the visible Block in place', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Before'),
      const CodePart('read me'),
      TextPart('more\n' * 70),
    ]);
    final code = keyed('code');
    final scroll = Scrollable.of(tester.element(section(0))).position;
    scroll.jumpTo(
      tester.getTopLeft(code).dy -
          tester.getTopLeft(find.byType(CustomScrollView).last).dy +
          2,
    );
    await tester.pumpAndSettle();
    final before = tester.getTopLeft(code);
    elsewhere(edit(.insert, at: 1, text: 'extra words ' * 25));
    await outlined(tester);
    expect(tester.getTopLeft(code), before);
  });

  testWidgets('a tall Section growing below keeps the visible line in place', (
    tester,
  ) async {
    final text = 'more\n' * 70;
    await kit.show(tester, [TextPart(text)]);
    final scroll = Scrollable.of(tester.element(section(0))).position;
    scroll.jumpTo(500);
    await tester.pumpAndSettle();
    final editor = editorOf(tester, 0);
    Rect? line() => editor.caretRect((para: 24, offset: 1));
    final before = line();
    expect(before, isNotNull);
    elsewhere(edit(.insert, at: text.length - 2, text: 'extra words ' * 25));
    await outlined(tester);
    expect(line(), before);
  });

  testWidgets('the Outline names the heading being read while scrolling', (
    tester,
  ) async {
    await kit.show(tester, [
      TextPart(
        [
          'Plan',
          'Days',
          for (var i = 0; i < 60; i++) 'Details',
          'Food',
        ].join('\n'),
      ),
    ]);
    final model = editorOf(tester, 0).model;
    for (final i in [0, 1, 62]) {
      model.restyle(i, .heading1);
    }
    await outlined(tester);
    expectOne(find.bySemanticsLabel('Outline, Plan'));
    Scrollable.of(tester.element(section(0))).position.jumpTo(500);
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('Outline, Days'));
    final outline = kit.workspace.currentPage.value!.outline;
    for (final h in outline.headings.skip(1).toList()) {
      outline.jump(h);
      await tester.pumpAndSettle();
      expectOne(find.bySemanticsLabel('Outline, ${h.title}'));
    }
    Scrollable.of(tester.element(section(0))).position.jumpTo(0);
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('Outline, Plan'));
    outline.jump(outline.headings.last);
    await tester.sendKeyEvent(.shiftLeft);
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('Outline, Food'));
  });

  testWidgets('--- breaks a Section and ⌫ at its start joins it again', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\nIdeas')]);
    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, .enter);
    await typeIn(tester, '---');
    await key(tester, .enter);
    expect(sections(), [
      ['Plan'],
      ['Ideas'],
    ]);
    expectOne(find.byKey(const Key('section-divider')));
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);
    expect(editorOf(tester, 1).caret, (para: 0, offset: 0));

    await key(tester, .backspace);
    expect(sections(), [
      ['Plan', 'Ideas'],
    ]);
    expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    await typeIn(tester, 'New ');
    expect(sections(), [
      ['Plan', 'New Ideas'],
    ]);
  });

  const headings = [
    TextPart('Plan', .heading1),
    TextPart('Days', .heading2),
    TextPart('Food', .heading3),
  ];

  testWidgets('the Outline waits for a third heading before reading changes', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan', .heading1)]);
    expect(outlineReads(), 0);
    elsewhere(edit(.splice, at: 1, text: 'My '));
    await outlined(tester);
    expect(outlineReads(), 0);
  });

  testWidgets('closed Pages and older versions never read the Outline', (
    tester,
  ) async {
    await kit.show(tester, headings);
    final before = outlineReads();
    for (final closed in [true, false]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: Material(
            child: WorkspacePage(
              key: ValueKey(closed),
              state: kit.workspace,
              open: kit.workspace.open.value!,
              closed: closed,
              version: !closed,
            ),
          ),
        ),
      );
      await outlined(tester);
    }
    expect(outlineReads(), before);
  });

  testWidgets('a narrow Outline waits for its shortcut and opens up to date', (
    tester,
  ) async {
    await kit.show(tester, headings);
    await tester.binding.setSurfaceSize(const Size(850, 700));
    await tester.pumpAndSettle();
    final before = outlineReads();
    elsewhere(edit(.splice, at: 1, text: 'My '));
    await outlined(tester);
    expect(outlineReads(), before);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await chord(tester, .shift, .keyO);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('Heading level 1, My Plan'));
    expect(outlineReads(), before + 1);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a visible Outline keeps up during continuous changes', (
    tester,
  ) async {
    await kit.show(tester, headings);
    final before = outlineReads();
    for (var i = 0; i < 6; i++) {
      elsewhere(edit(.splice, at: 1, text: 'A'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 220));
    }
    expect(outlineReads(), before + 1);
    await outlined(tester);
    expectOne(find.bySemanticsLabel('Outline, AAAAAAPlan'));
  });

  testWidgets('a lost Outline target does not pin the current heading', (
    tester,
  ) async {
    await kit.show(tester, [...headings, const TextPart('End', .heading1)]);
    final views = kit.workspace.currentPage.value!;
    final outline = views.outline;
    final gone = outline.headings.last;
    kit.change(mutation(.removeView, page: kit.page, view: gone.view));
    await tester.pumpAndSettle();
    expect(views.indexOf(gone.view), isNull);
    outline.jump(gone);
    await tester.pumpAndSettle();
    outline.readAt(0, Offset.zero);
    expectOne(find.bySemanticsLabel('Outline, Plan'));
  });

  testWidgets('a selection in one of several paragraphs added since the '
      'Section was opened takes a link', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    for (final line in ['One', 'Two']) {
      await key(tester, .enter);
      await typeIn(tester, line);
    }
    editorOf(tester, 0).select((para: 2, offset: 0), (para: 2, offset: 3));
    await tester.pump();
    await chord(tester, .meta, .keyK);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    await tap(tester, find.text('Add link').last);
    final added = editorOf(tester, 0).model.paras[2];
    expect(added.marksAt(0)[BridgeMarkKind.link]?.url, 'https://plan.dev');
    expect(added.text, 'Two');
  });

  testWidgets('a change from elsewhere that arrives while typed text is being '
      'written shows once the write is done', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    String shown() => editorOf(tester, 0).model.paras.single.text;
    final acknowledged = kit.core.ackGate = Completer<void>();
    await typeIn(tester, 's');
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await tester.pumpAndSettle();
    expect(shown(), 'Plans');
    await letArrive(tester, acknowledged);
    expect(shown(), 'Our Plans');
  });

  testWidgets('a change from elsewhere that arrives while typed text is being '
      'written shows even when that write fails', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    String shown() => editorOf(tester, 0).model.paras.single.text;
    final gate = kit.core.gate = Completer<void>();
    kit.core
      ..gatedKinds = {.editSection}
      ..refuseNext = 1;
    await typeIn(tester, 's');
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await tester.pumpAndSettle();
    expect(shown(), 'Plans');
    await letArrive(tester, gate);
    expect(shown(), 'Our Plan');
  });

  testWidgets('the Code shortcut leaves marked text intact', (tester) async {
    await showAt(tester, 'The plan', 0);
    editorOf(tester, 0)
      ..select((para: 0, offset: 4), (para: 0, offset: 8))
      ..toggle(.bold)
      ..select((para: 0, offset: 0));
    await typeIn(tester, codeShortcut);
    expect(sections().single.single, '${codeShortcut}The plan');
    expect(
      editorOf(tester, 0).model.paras.single.marks.single.mark.kind,
      BridgeMarkKind.bold,
    );
  });

  testWidgets('letters typed while a formatting change is refused stay', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 0));
    final gate = kit.core.gate = Completer<void>();
    kit.core
      ..gatedKinds = {.editSection}
      ..refuseNext = 1;
    editorOf(tester, 0)
      ..select((para: 0, offset: 0), (para: 0, offset: 4))
      ..toggle(.bold)
      ..select((para: 0, offset: 4));
    await typeIn(tester, 's');
    await letArrive(tester, gate);
    expect(sections(), [
      ['Plans'],
    ]);
    final model = editorOf(tester, 0).model;
    expect(model.paras.single.text, 'Plans');
    expect(
      model.covered((para: 0, offset: 0), (para: 0, offset: 4), .bold),
      isFalse,
    );
    for (var time = 0; time < 2; time++) {
      editorOf(tester, 0)
        ..select((para: 0, offset: 0), (para: 0, offset: 4))
        ..clearMarks();
      await tester.pumpAndSettle();
    }
    await tester.pump(readBackPause);
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).model.paras.single.text, 'Our Plans');
  });

  testWidgets('a click below a focused Section that is still saving types into '
      'a new paragraph', (tester) async {
    await showAt(tester, 'Hello', 5);
    final gate = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.editSection};
    await typeIn(tester, ' world');
    await tapAndPump(tester, find.byKey(const Key('page-tail')));
    await typeIn(tester, '!');
    await letArrive(tester, gate);
    expect(sections(), [
      ['Hello world', '!'],
    ]);
  });

  testWidgets(
    '↓ in the title waits for the Section window, then lands on that Section',
    (tester) async {
      await kit.show(tester, [
        const CodePart('x = 1'),
        for (var board = 0; board < 120; board++) const WhiteboardPart(),
        const TextPart('Hello'),
      ]);
      await tester.pump(const Duration(seconds: 2));
      final section = kit.core.viewsOf(kit.page)[121].id;
      final views = PageViews(kit.workspace, kit.page);
      addTearDown(views.dispose);
      await views.viewAt(0);
      expect(views.floorOf(kit.core.viewsOf(kit.page).first.id), isNotNull);
      views.caretAfter(-1, sectionFirst: true);
      expect(views.caret.value, isNull);
      await views.viewAt(121);
      expect(views.caret.value?.view, section);
      expect(views.textFrom(0, 1)?.id, section);
    },
  );

  testWidgets('⌫ below a Table joins nothing', (tester) async {
    await kit.show(tester, [
      const TextPart('Above'),
      TablePart(expenses),
      const TextPart('Below'),
    ]);
    await place(tester, 1, (para: 0, offset: 0));
    await key(tester, .backspace);
    expect(kit.applied(.joinSection), isEmpty);
  });

  testWidgets('a paragraph added below an unshown Section waits for its text '
      'to be saved', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final views = PageViews(kit.workspace, kit.page);
    addTearDown(views.dispose);
    await views.viewAt(0);
    final saving = Completer<void>();
    views.trackWrites(kit.blockAt(0), saving.future);
    views.caretAfter(0);
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Hello'],
    ]);
    await letArrive(tester, saving);
    expect(sections(), [
      ['Hello', ''],
    ]);
  });

  testWidgets('a click below a Section that is still loading adds the '
      'paragraph once it has loaded', (tester) async {
    await kit.show(tester, const [
      TextPart('Hello'),
    ], before: () => kit.core.deferReads(.section));
    final views = kit.workspace.currentPage.value!;
    views.caretAfter(views.count! - 1);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Hello', ''],
    ]);
    await tap(tester, find.byKey(const Key('page-tail')));
    expect(sections(), [
      ['Hello', ''],
    ]);
  });

  testWidgets('⌘K adds a link to selected text and otherwise searches, also '
      'in a link', (tester) async {
    await showAt(tester, 'Read the plan', 9);
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 9), (para: 0, offset: 13));
    editor.paste('https://plan.dev');
    editor.place((para: 0, offset: 11));
    await tester.pump();
    await chord(tester, .meta, .keyK);
    expectNone(find.byKey(const Key('link address')));
    expectOne(find.byKey(const Key('command center')));
  });

  testWidgets('Save in the link dialog and in the Edit link dialog opened from '
      'the hover card returns focus to the Section', (tester) async {
    await kit.show(tester, const [TextPart('Read the plan')]);
    await tapAndPump(tester, find.byKey(const Key('page-title')));
    editorOf(tester, 0).focus.requestFocus();
    editorOf(tester, 0).select((para: 0, offset: 9), (para: 0, offset: 13));
    await tester.pump();
    await chord(tester, .meta, .keyK);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    kit.workspace.dropPendingPlacements();
    await tap(tester, find.text('Add link').last);
    expectNone(find.byKey(const Key('link address')));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await tapAndPump(tester, find.byKey(const Key('page-title')));
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    final linked = fieldOf(
      tester,
      0,
    ).rectOf(const TextRange(start: 11, end: 12))!;
    await mouse.moveTo(linked.center);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit'));
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev/2');
    kit.workspace.dropPendingPlacements();
    await tap(tester, find.text('Save'));
    expectNone(find.byKey(const Key('link address')));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await mouse.removePointer();
    await tester.pumpAndSettle();
  });

  testWidgets('inline formulas keep burst order while references load', (
    tester,
  ) async {
    await showAt(tester, 'Sum end', 4);
    kit.core.deferReads(.tables);
    for (final expression in ['1+2', '2*3*4', '3+4']) {
      strike(tester, '=');
      for (final digit in expression.split('')) {
        strike(tester, digit);
      }
      await tester.sendKeyEvent(.enter);
      strike(tester, ' ');
    }
    await place(tester, 0, (para: 0, offset: 0));
    strike(tester, 'X');
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(sections().single.single, 'XSum 3 24 7 end');
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
  });

  for (final (at, expected) in [
    (1, 'XSum 3end'),
    (5, 'Sum X3end'),
    (7, 'Sum =1X+2end'),
    (9, 'Sum 3Xend'),
    (12, 'Sum 3moreendX'),
  ]) {
    testWidgets('inline formulas respect a concurrent insertion at $at', (
      tester,
    ) async {
      await showAt(tester, 'Sum end', 4);
      strike(tester, '=');
      await typeIn(tester, '1+2');
      final gate = kit.core.gate = Completer<void>();
      await key(tester, .enter);
      elsewhere(edit(.insert, at: at, text: 'X'));
      if (at == 12) await typeIn(tester, 'more');
      await letArrive(tester, gate);
      expect(sections().single.single, expected);
      if (at == 12) {
        await typeIn(tester, '!');
        expect(sections().single.single, 'Sum 3more!endX');
      }
    });
  }

  testWidgets(
    'inline formulas keep composition, clicks and unfinished text on leaving',
    (tester) async {
      await showAt(tester, 'Sum ', 4);
      strike(tester, '=');
      await (macOf(tester)..hear()).compose('´');
      await tester.pumpAndSettle();
      await (macOf(tester)..hear()).type('é');
      await tester.pumpAndSettle();
      final word = fieldOf(
        tester,
        0,
      ).rectOf(const TextRange(start: 0, end: 1))!;
      await tester.tapAt(word.centerLeft);
      await tester.pumpAndSettle();
      expect(sections().single.single, 'Sum =é');
      await place(tester, 0, (para: 0, offset: 6));
      strike(tester, ' ');
      strike(tester, '=');
      strike(tester, '4+');
      kit.workspace.newPage(kit.core.areas.first.id);
      await tester.pumpAndSettle();
      expect(sections().single.single, 'Sum =é =4+');
    },
  );

  testWidgets('inline formulas leave a refusal as prose and free Enter', (
    tester,
  ) async {
    await showAt(tester, 'Sum ', 4);
    strike(tester, '=');
    await typeIn(tester, '1+');
    final writes = kit.applied(.editSection).length;
    await key(tester, .enter);
    expect(kit.applied(.editSection).length, writes);
    expect(sections().single.single, 'Sum =1+');
    expect(
      tester
          .widgetList<Menu>(find.byType(Menu))
          .expand((m) => m.entries)
          .whereType<MenuHeading>(),
      isNotEmpty,
    );
    await key(tester, .enter);
    await typeIn(tester, 'a ');
    await typeIn(tester, '=');
    await typeIn(tester, ' b');
    await key(tester, .enter);
    expect(sections().single, ['Sum =1+', 'a = b', '']);
    expect(kit.workspace.heldText, isEmpty);
  });

  testWidgets(
    'inline formulas bind a suggested field only on Enter and undo to prose',
    (tester) async {
      await kit.show(tester, [const TextPart('Sum '), TablePart(expenses)]);
      await place(tester, 0, (para: 0, offset: 4));
      await typeIn(tester, '=');
      await typeIn(tester, 'SUM(Expenses.Am');
      await key(tester, .arrowDown);
      await key(tester, .tab);
      await typeIn(tester, ')');
      final expression = sections().single.single;
      expect(expression, contains('Expenses.Amount'));
      await key(tester, .enter);
      expect(sections().single.single, 'Sum 180.2');
      await kit.workspace.undo();
      await tester.pumpAndSettle();
      expect(sections().single.single, expression);
    },
  );

  String field(WidgetTester t) => editorOf(t, 0).model.field.text;

  Future<void> submit(WidgetTester t, String source) async {
    await showAt(t, 'Sum end', 4);
    kit.core.deferReads(.tables);
    await typeIn(t, source);
    await key(t, .enter);
    expect(field(t), 'Sum ${source}end');
    expect(sections().single.single, field(t));
  }

  testWidgets(
    'inline formulas submit the whole corrected expression from inside',
    (t) async {
      await showAt(t, 'Sum end', 4);
      await typeIn(t, '=5+10');
      await key(t, .arrowLeft);
      await typeIn(t, '2');
      await key(t, .arrowRight);
      await key(t, .arrowLeft);
      await key(t, .backspace);
      await key(t, .delete);
      final editor = editorOf(t, 0);
      editor.select((para: 0, offset: 5), (para: 0, offset: 6));
      await typeIn(t, '12');
      await key(t, .arrowLeft);
      await key(t, .enter);
      await typeIn(t, '!');
      expect(sections().single.single, 'Sum 13!end');
    },
  );

  testWidgets(
    'inline formulas allow Home and End and stop when the equals is removed',
    (t) async {
      await showAt(t, '', 0);
      await typeIn(t, '=5+10');
      await key(t, .home);
      await key(t, .end);
      await key(t, .home);
      await key(t, .arrowRight);
      await key(t, .enter);
      expect(sections().single.single, '15');
      await typeIn(t, ' ');
      await typeIn(t, '=3+4');
      await place(t, 0, (para: 0, offset: 3));
      await key(t, .backspace);
      await key(t, .enter);
      expect(sections().single, ['15 ', '3+4']);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.linux),
  );

  testWidgets('scrolling over a loading Section keeps focus out', (t) async {
    await kit.show(t, [
      const TextPart('Plan'),
      for (var i = 0; i < 10; i++) const CodePart('one\ntwo\nthree\nfour'),
    ], before: () => kit.core.deferReads(.section));
    final block = find.byType(SectionBlock).first;
    final start = t.getTopLeft(block).dy;
    await t.drag(block, const Offset(0, -70));
    await t.pumpAndSettle();
    expect(t.getTopLeft(block).dy, lessThan(start));
    kit.core.resumeReads();
    await t.pumpAndSettle();
    await key(t, .backspace);
    expect(kit.texts.first, 'Plan');
    expect(editorOf(t, 0).focus.hasFocus, isFalse);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  for (final cancel in [true, false]) {
    testWidgets(
      'Section loads during a ${cancel ? 'cancelled press' : 'tap'}',
      (t) async {
        await kit.show(t, const [
          TextPart('Plan'),
        ], before: () => kit.core.deferReads(.section));
        final finger = await t.startGesture(
          t.getCenter(find.byType(SectionBlock)),
        );
        kit.core.resumeReads();
        await t.pumpAndSettle();
        expect(editorOf(t, 0).focus.hasFocus, isFalse);
        await (cancel ? finger.cancel() : finger.up());
        await t.pumpAndSettle();
        expect(editorOf(t, 0).focus.hasFocus, !cancel);
      },
    );
  }

  testWidgets('opening click places the caret when the Section arrives', (
    t,
  ) async {
    await kit.show(t, const [
      TextPart('Plan'),
    ], before: () => kit.core.deferReads(.section));
    await t.tap(find.byType(SectionBlock));
    kit.core.resumeReads();
    await t.pumpAndSettle();
    expect(editorOf(t, 0).focus.hasFocus, isTrue);
    await typeIn(t, 's');
    expect(kit.texts.single, 'Plans');
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  testWidgets('a later click cancels placement in a loading Section', (
    t,
  ) async {
    await kit.show(t, const [
      TextPart('Plan'),
    ], before: () => kit.core.deferReads(.section));
    await t.tap(find.byType(SectionBlock));
    await t.tap(find.byKey(const Key('page-title')));
    kit.core.resumeReads();
    await t.pumpAndSettle();
    expect(editorOf(t, 0).focus.hasFocus, isFalse);
  });

  testWidgets('opening parenthesis survives inline function completion', (
    t,
  ) async {
    await showAt(t, 'Sum end', 4);
    await typeIn(t, '=1+SU(3)+2');
    for (var i = 0; i < 5; i++) {
      await key(t, .arrowLeft);
    }
    await key(t, .tab);
    await typeIn(t, '2+');
    await key(t, .enter);
    expect(sections().single.single, 'Sum 8end');
  });

  testWidgets('inline formulas complete at a click and preserve the rest', (
    t,
  ) async {
    await showAt(t, 'Sum end', 4);
    await typeIn(t, '=SU +2');
    final word = fieldOf(t, 0).rectOf(const TextRange(start: 6, end: 7))!;
    await t.tapAt(word.centerRight - const Offset(1, 0));
    await t.pumpAndSettle();
    await key(t, .tab);
    await typeIn(t, '3)');
    await key(t, .enter);
    expect(sections().single.single, 'Sum 5end');
  });

  testWidgets('inline formulas end at a pasted line and keep its text', (
    t,
  ) async {
    await showAt(t, 'Sum end', 4);
    await typeIn(t, '=');
    editorOf(t, 0).paste('1+2\n');
    await key(t, .enter);
    await outlined(t);
    expect(sections().single.join(), 'Sum =1+2end');
  });

  for (final action in ['append', 'insert', 'paste']) {
    testWidgets('inline formulas distinguish equal digits on $action', (
      t,
    ) async {
      await submit(t, '=5+10');
      final inside = action != 'append';
      if (inside) await key(t, .arrowLeft);
      if (action == 'paste') {
        editorOf(t, 0).paste('0');
      } else {
        await typeIn(t, '0');
      }
      kit.core.resumeReads();
      await outlined(t);
      expect(sections().single.single, inside ? 'Sum =5+100end' : 'Sum 150end');
    });
  }

  for (final undo in [false, true]) {
    testWidgets('inline formulas keep corrections with undo=$undo', (t) async {
      await submit(t, '=1+2');
      if (undo) await kit.workspace.undo();
      await key(t, .backspace);
      await typeIn(t, '5');
      kit.core.resumeReads();
      await outlined(t);
      expect(sections().single.single, 'Sum =1+5end');
    });
  }

  testWidgets('inline formulas keep a dead key inside the source', (t) async {
    await submit(t, '=1+2');
    await place(t, 0, (para: 0, offset: 6));
    await (macOf(t)..hear()).compose('´');
    kit.core.resumeReads();
    await outlined(t);
    await (macOf(t)..hear()).type('é');
    await outlined(t);
    expect(sections().single.single, 'Sum =1é+2end');
  });

  testWidgets('inline formulas keep deletion across an invalid source', (
    t,
  ) async {
    await submit(t, '=1+');
    final editor = editorOf(t, 0);
    editor.select((para: 0, offset: 0), editor.caret);
    await typeIn(t, 'New ');
    kit.core.resumeReads();
    await outlined(t);
    expect(sections().single.single, 'New end');
  });

  for (final (remove, expected) in [
    (0, "Sum =1+2moreend"),
    (1, "Sum moreend"),
    (5, "moreend"),
  ]) {
    testWidgets(
      'inline formulas respect input on refused swap, deleted=$remove',
      (t) async {
        await showAt(t, 'Sum end', 4);
        await typeIn(t, '=1+2');
        final gate = kit.core.gate = Completer<void>();
        kit.core.refuseNext = 1;
        await key(t, .enter);
        expect(
          editorOf(t, 0).model.valueAt((para: 0, offset: 4))?.formula,
          '1+2',
        );
        if (remove == 1) await key(t, .backspace);
        if (remove == 5) {
          editorOf(t, 0).select((para: 0, offset: 0), editorOf(t, 0).caret);
        }
        await typeIn(t, 'more');
        await letArrive(t, gate);
        await outlined(t);
        expect(sections().single.single, expected);
        expect(kit.workspace.heldText, isEmpty);
      },
    );
  }
  testWidgets('inline formulas keep typing in place on a refused text write', (
    t,
  ) async {
    await showAt(t, 'Sum end', 4);
    for (final c in '=1+'.split('')) {
      await typeIn(t, c);
    }
    final gate = kit.core.gate = Completer<void>();
    kit.core.refuseNext = 1;
    await typeIn(t, '2');
    await key(t, .enter);
    await typeIn(t, 'more');
    expect(field(t), 'Sum =1+2moreend');
    await letArrive(t, gate);
    kit.core.resumeReads();
    await outlined(t);
    expect(await kit.workspace.mayClose(() {}), isTrue);
    expect(sections().single.single, anyOf('Sum =1+2moreend', 'Sum 3moreend'));
  });

  testWidgets(
    'inline formulas keep the caret through a refusal and a distant edit',
    (t) async {
      await submit(t, '=1+');
      elsewhere(edit(.insert, at: 11, text: 'X'));
      await typeIn(t, 'more');
      expect(field(t), startsWith('Sum =1+moreend'));
      kit.core.resumeReads();
      await outlined(t);
      expect(sections().single.single, 'Sum =1+moreendX');
    },
  );

  testWidgets('inline formulas keep text between two refusals', (t) async {
    await submit(t, '=1+');
    await typeIn(t, ' and ');
    await typeIn(t, '=3+');
    await key(t, .enter);
    await place(t, 0, (para: 0, offset: 10));
    await typeIn(t, 'X');
    expect(field(t), 'Sum =1+ anXd =3+end');
    kit.core.resumeReads();
    await outlined(t);
    expect(sections().single.single, 'Sum =1+ anXd =3+end');
  });

  for (final platform in [TargetPlatform.linux, TargetPlatform.macOS]) {
    testWidgets('inline formulas keep composition through Undo on $platform', (
      t,
    ) async {
      await submit(t, '=1+2');
      await (macOf(t)..hear()).compose('に');
      await t.pumpAndSettle();
      expect(field(t), 'Sum =1+2にend');
      await chord(
        t,
        defaultTargetPlatform == TargetPlatform.macOS
            ? .metaLeft
            : .controlLeft,
        .keyZ,
      );
      expect(field(t), 'Sum =1+2にend');
      kit.core.resumeReads();
      await outlined(t);
      await (macOf(t)..hear()).type('日本');
      await outlined(t);
      expect(sections().single.single, 'Sum =1+2日本end');
    }, variant: TargetPlatformVariant.only(platform));
  }

  for (final cut in [false, true]) {
    testWidgets(
      'inline formulas let submitted text be ${cut ? 'cut' : 'copied'}',
      (t) async {
        await submit(t, '=1+2');
        var clip = '';
        pageClipboard((value) => clip = value.text!);
        editorOf(t, 0).select((para: 0, offset: 4), (para: 0, offset: 8));
        await chord(t, .meta, cut ? .keyX : .keyC);
        kit.core.resumeReads();
        await outlined(t);
        expect(clip, contains('=1+2'));
        expect(sections().single.single, cut ? 'Sum end' : 'Sum 3end');
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );
  }
  testWidgets('inline formulas preserve a replacement from another writer', (
    tester,
  ) async {
    await showAt(tester, 'Sum end', 4);
    await typeIn(tester, '=1+2');
    final gate = kit.core.ackGate = Completer<void>();
    await key(tester, .enter);
    kit.change(
      mutation(
        .editSection,
        page: kit.page,
        block: kit.blockAt(0),
        edits: [
          edit(.splice, at: 5, end: 6),
          edit(.value, at: 5, text: '6*7'),
        ],
      ),
    );
    await key(tester, .backspace);
    await typeIn(tester, '5');
    await letArrive(tester, gate);
    expect(sections().single.single, contains('42'));
    expect(sections().single.single, contains('5'));
  });

  for (final swapped in [false, true]) {
    testWidgets(
      'inline formulas keep composition before a distant edit, swapped=$swapped',
      (t) async {
        final gate = Completer<void>();
        if (swapped) {
          await showAt(t, 'Sum end', 4);
          await typeIn(t, '=1+2');
          kit.core.gate = gate;
          await key(t, .enter);
        } else {
          await submit(t, '=1+2');
        }
        elsewhere(edit(.insert, at: 12, text: 'X'));
        await (macOf(t)..hear()).compose('に');
        if (swapped) {
          await letArrive(t, gate);
        } else {
          kit.core.resumeReads();
          await outlined(t);
          expect(field(t), contains('=1+2に'));
        }
        await (macOf(t)..hear()).type('日本');
        await outlined(t);
        expect(sections().single.single, 'Sum 3日本endX');
      },
    );
  }

  testWidgets('inline formulas undo an unacknowledged swap once', (t) async {
    await showAt(t, 'Sum end', 4);
    await typeIn(t, '=1+2');
    final gate = kit.core.gate = Completer<void>();
    await key(t, .enter);
    final undo = kit.workspace.undo();
    await letArrive(t, gate);
    await undo;
    await outlined(t);
    await key(t, .backspace);
    await typeIn(t, '5');
    expect(sections().single.single, 'Sum =1+5end');
  });

  testWidgets('inline formulas keep the next expression through a held write', (
    tester,
  ) async {
    await showAt(tester, 'Sum end', 4);
    await typeIn(tester, '=1+2');
    final gate = kit.core.gate = Completer<void>();
    await key(tester, .enter);
    strike(tester, ' ');
    strike(tester, '=');
    await typeIn(tester, '6+1');
    await letArrive(tester, gate);
    await outlined(tester);
    await key(tester, .enter);
    await typeIn(tester, 'X');
    expect(sections().single.single, 'Sum 3 7Xend');
  });

  const chart = ChartPart(BridgeChartSetup(kind: .bar, value: .count));
  void rename(BridgeView view, String name) => kit.change(
    mutation(.renameView, page: kit.page, view: view.id, text: name),
  );

  testWidgets(
    'inline formulas complete whole quoted names and refuse a different target',
    (tester) async {
      await kit.show(tester, const [TextPart('Sum end'), chart, chart]);
      rename(kit.views[1], 'Revenue-Net');
      await place(tester, 0, (para: 0, offset: 4));
      await typeIn(tester, "='Revenue-Ne");
      for (var i = 0; i < 2; i++) {
        await key(tester, .tab);
        expect(sections().single.single, "Sum ='Revenue-Net'end");
      }
      rename(kit.views[1], 'Old');
      rename(kit.views.last, 'Revenue-Net');
      await key(tester, .enter);
      expect(sections().single.single, "Sum ='Revenue-Net'end");
    },
  );

  testWidgets(
    'inline formulas quote reserved references and refuse ambiguous names',
    (tester) async {
      await kit.show(tester, const [TextPart('Sum '), chart, chart]);
      rename(kit.views[1], 'TRUE');
      await place(tester, 0, (para: 0, offset: 4));
      await typeIn(tester, '=TRU');
      await key(tester, .arrowDown);
      await key(tester, .enter);
      expect(sections().single.single, contains("'TRUE'"));
      rename(kit.views.last, 'TRUE');
      await key(tester, .enter);
      expect(sections().single.single, contains("'TRUE'"));
      await key(tester, .enter);
      expect(sections().single.length, 2);
      final chartView = kit.views.last;
      rename(chartView, '123');
      await typeIn(tester, "='TRUE'+'123'");
      await key(tester, .enter);
      final value = kit
          .applied(.editSection)
          .last
          .edits
          .singleWhere((e) => e.kind == .value);
      expect(value.text, contains(kit.views[1].block));
      expect(value.text, contains(chartView.block));
    },
  );

  testWidgets('inline formulas leave comparison and arrow prefixes as prose', (
    tester,
  ) async {
    await showAt(tester, 'Sum end', 4);
    for (final prose in ['==', '=>']) {
      await typeIn(tester, prose);
      await key(tester, .enter);
      for (final letter in prose.split('')) {
        await typeIn(tester, letter);
      }
      await key(tester, .enter);
    }
    expect(sections().single, ['Sum ==', '==', '=>', '=>', 'end']);
  });

  testWidgets('inline formulas leave escaped text and inline code alone', (
    tester,
  ) async {
    await showAt(tester, 'Sum ', 4);
    kit.core.deferReads(.tables);
    strike(tester, '=');
    await tester.sendKeyEvent(.escape);
    strike(tester, '2+3');
    kit.core.resumeReads();
    await key(tester, .enter);
    editorOf(tester, 0).toggle(.code);
    await typeIn(tester, '=3+4');
    await key(tester, .enter);
    expect(sections().single, ['Sum =2+3', '=3+4', '']);
  });

  testWidgets('inline formulas resolve the complete linked path', (
    tester,
  ) async {
    const cost = BridgeField(
      id: 'cost',
      name: 'Cost',
      kind: .link,
      link: 'expenses',
      options: [],
      formula: '',
    );
    await kit.show(tester, [
      const TextPart('Sum '),
      TablePart(expenses, hidden: 'expenses'),
      TablePart(const [], name: 'Plans', fields: [expenseFields.first, cost]),
    ]);
    await place(tester, 0, (para: 0, offset: 4));
    await typeIn(tester, '=COUNT(Plans.Cost.Expenses.Am');
    await key(tester, .tab);
    await typeIn(tester, ')');
    await key(tester, .enter);
    final formula = kit
        .applied(.editSection)
        .last
        .edits
        .singleWhere((e) => e.kind == .value)
        .text;
    expect(
      formula,
      contains('{${kit.blockAt(1)}.${kit.id('cost')}}.{${kit.id('amount')}}'),
    );
  });

  testWidgets('a click on a value edits its formula, which replaces the chip', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '=');
    await typeIn(tester, '1+2');
    await key(tester, .enter);
    expect(sections(), [
      ['Spent 3'],
    ]);

    expect(editorOf(tester, 0).caret, (para: 0, offset: 7));
    final value = fieldOf(tester, 0).rectOf(const TextRange(start: 6, end: 7))!;
    await tester.tapAt(value.centerLeft + const Offset(2, 0));
    await tester.pumpAndSettle();
    expectOne(find.byType(FormulaField));
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: '1+2*2', selection: .collapsed(offset: 5)),
    );
    await tester.pumpAndSettle();
    kit.core.deferReads(.section);
    await key(tester, .enter);
    kit.workspace.dropPendingPlacements();
    editorOf(tester, 0).select((para: 0, offset: 0));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 0, offset: 0));
    expect(sections(), [
      ['Spent 5'],
    ]);
  });

  testWidgets(
    '↓ in the title, then a click into a Table while the new Section is saving, moves no caret',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.addSection};
      await key(tester, .arrowDown);
      await tester.sendKeyEvent(.enter);
      await tester.tap(
        kit.inTable(
          find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
        ),
      );
      await letArrive(tester, kit.core.gate!);
      expect(sections(), [
        [''],
      ]);
      expect(editorOf(tester, 0).focus.hasFocus, isFalse);
    },
  );

  testWidgets(
    'a Section split whose write is still saving moves no caret after a click into a Table',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan\nIdeas'),
        TablePart(expenses),
      ]);
      await place(tester, 0, (para: 0, offset: 4));
      await key(tester, .enter);
      await typeIn(tester, '---');
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.breakSection};
      await key(tester, .enter);
      await tester.tap(
        kit.inTable(
          find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
        ),
      );
      await letArrive(tester, kit.core.gate!);
      expect(editorOf(tester, 1).focus.hasFocus, isFalse);
    },
  );

  testWidgets('typing drops a caret target held past the end of a Section', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('One')]);
    final views = kit.workspace.currentPage.value!;
    views.moveCaret(Caret(views.at(0)!.id, 10));
    await tester.pumpAndSettle();
    await typeIn(tester, 'abcdefgh');
    expect(editorOf(tester, 0).caret, (para: 0, offset: 11));
    views.moveCaret(Caret(views.at(0)!.id, 20));
    await tester.pumpAndSettle();
    await key(tester, .arrowLeft);
    elsewhere(edit(.insert, at: 11, text: 'abcdefghij'));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 0, offset: 10));
  });

  testWidgets('↓ enters a loading Code Block until a click drops it', (
    tester,
  ) async {
    await kit.show(
      tester,
      const [CodePart('x = 1')],
      before: () => kit.core.deferReads(.code),
      settle: false,
    );
    await tester.tap(find.byKey(const Key('page-title')));
    await keyAndPump(tester, .arrowDown);
    kit.workspace.dropPendingPlacements();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(kit.core.viewsOf(kit.page), hasLength(1));
    final code = linesIn(tester, find.byKey(const Key('code')));
    expect(code.widget.focusNode.hasFocus, isFalse);
  });

  testWidgets('a click drops a ↓ that still waits for the view list', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenses),
      for (var board = 0; board < 119; board++) const WhiteboardPart(),
    ]);
    await tester.tap(find.byKey(const Key('page-title')));
    kit.core.deferReads(.views);
    await key(tester, .arrowDown);
    kit.workspace.dropPendingPlacements();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(kit.applied(.addSection), isEmpty);
  });

  testWidgets('the Command Center drops the caret move of a saving split', (
    tester,
  ) async {
    await showAt(tester, 'Plan\nIdeas', 4);
    await key(tester, .enter);
    await typeIn(tester, '---');
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.breakSection};
    await key(tester, .enter);
    await chord(tester, .metaLeft, .keyK);
    await letArrive(tester, kit.core.gate!);
    expect(editorOf(tester, 1).focus.hasFocus, isFalse);
  });

  testWidgets('a Down into a Paragraph not built yet keeps a click that came '
      'after it', (tester) async {
    await kit.show(tester, const [TextPart('one')]);
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 1));
    editor.model.split((para: 0, offset: 1));
    await tester.sendKeyEvent(.arrowDown);
    kit.workspace.dropPendingPlacements();
    editor.select((para: 1, offset: 2));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 1, offset: 2));
  });
}
