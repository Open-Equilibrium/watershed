import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart' show Key, Rect;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_binding.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/comments.dart';
import 'package:liquid/src/workspace/section/section_model.dart' show edit;
import 'package:liquid/src/workspace/text_block.dart';

import 'comments_kit.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

BridgeElement _stroke(double x, double y) {
  final ink = [
    for (var at = 0; at < 8; at++) InkPoint(x + at * 5, y + at % 3, 0.5),
  ];
  return newElement(
    .stroke,
    frame: pointsBounds(ink),
    color: InkName.data3,
    width: 1,
    points: packPoints(ink),
  );
}

BridgeElement _box(double x, double y) => newElement(
  .shape,
  frame: .fromLTWH(x, y, 40, 30),
  color: InkName.data2,
  width: 1,
);

List<BridgeElement> _boundTo(String box) => [
  newElement(
    .shape,
    frame: const .fromLTWH(10, 10, 70, 80),
    color: InkName.data2,
    width: 1,
    shape: .line,
    binding: BridgeBinding(end: BridgeAnchor(element: box, x: -1, y: 0)),
  ),
  newElement(
    .text,
    frame: const .fromLTWH(20, 90, 40, 20),
    color: InkName.text,
    width: 1,
    text: 'In it',
    binding: BridgeBinding(centredIn: box),
  ),
];

String _seen(BridgeElement element) => [
  element.id,
  element.kind.name,
  for (final side in [element.x, element.y, element.w, element.h])
    side.toStringAsFixed(3),
  element.color,
  element.width,
  element.text,
  element.points.join(','),
].join(' ');

void main() {
  final kit = CommentKit();

  int reads(BridgeQueryKind kind) =>
      kit.core.asked.where((query) => query.kind == kind).length;

  BridgeDrawing stored(BoardController board) =>
      kit.core.ask(.drawing, page: kit.page, block: board.view.block).drawing!;

  void elsewhere(
    BoardController board, {
    List<BridgeElement> add = const [],
    List<BridgeElementChange> change = const [],
    List<String> remove = const [],
  }) => kit.change(
    mutation(
      .editDrawing,
      page: kit.page,
      block: board.view.block,
      drawing: BridgeDrawingEdit(add: add, change: change, remove: remove),
    ),
  );

  void same(BoardController board, String reason) => expect(
    board.elements.map(_seen).toList(),
    settled(stored(board).elements).map(_seen).toList(),
    reason: reason,
  );

  testWidgets('a whiteboard asks for nothing after its own change, and once '
      'after one made elsewhere', (tester) async {
    await kit.show(tester, [
      WhiteboardPart([for (var at = 0; at < 50; at++) _stroke(20, 20.0 + at)]),
    ]);
    final board = kit.boardOf(tester);
    Future<int> asked(Object? Function() change) async {
      final before = reads(.drawing);
      if (change() case final Future<Object?> done) await done;
      await tester.pumpAndSettle();
      same(board, 'as stored');
      return reads(.drawing) - before;
    }

    expect(await asked(() => board.edit(add: [_stroke(90, 90)])), 0);
    final mine = board.elements.last;
    expect(isStored(mine), isTrue);
    expect(
      await asked(() => board.edit(change: [changeOf(mine, color: '#112233')])),
      0,
    );
    expect(await asked(() => board.edit(remove: [mine.id!])), 0);
    expect(await asked(board.toggleStyle), 0);
    expect(board.style, stored(board).style);
    expect(await asked(() => elsewhere(board, add: [_stroke(5, 5)])), 1);
    expect(
      await asked(() {
        final edited = board.edit(add: [_stroke(9, 9)]);
        elsewhere(board, add: [_stroke(7, 7)]);
        return edited;
      }),
      1,
    );
    final standing = board.elements.first;
    expect(await asked(() => board.edit(change: [changeOf(standing)])), 1);
    expect(await asked(() => elsewhere(board, add: [_stroke(3, 3)])), 1);
    kit.core.refuseNext = 1;
    expect(await asked(() => board.edit(add: [_stroke(1, 1)])), 1);
    expect(await asked(() => board.edit(add: [_stroke(1, 1)])), 0);
  });

  for (final (what, paged) in [('a page of a PDF', true), ('pieces', false)]) {
    testWidgets('a refused stroke on $what goes away again', (tester) async {
      await kit.show(tester, [
        WhiteboardPart([_stroke(20, 20)]),
      ]);
      final board = kit.boardOf(tester);
      if (paged) board.sheets = const [Rect.fromLTWH(0, 0, 600, 800)];
      board.notifyListeners();
      await tester.pumpAndSettle();
      kit.core.refuseNext = 1;
      final first = board.elements.single;
      unawaited(
        board.edit(
          add: [
            copyElement(_stroke(90, 90), replaces: paged ? null : first.id),
          ],
          remove: [if (!paged) first.id!],
        ),
      );
      expect(board.elements.last.id, startsWith(pendingPrefix));
      await tester.pumpAndSettle();
      same(board, 'as stored');
      expect(board.elements, hasLength(1));
    });
  }

  for (final dragged in [false, true]) {
    testWidgets(
      'an arrow and a text stay where they are stored when their '
      'box goes, ${dragged ? 'also after a drag that ends where it began' : 'after it was moved elsewhere'}',
      (tester) async {
        await kit.show(tester, [
          WhiteboardPart([_box(80, 80)]),
        ]);
        final board = kit.boardOf(tester);
        final box = board.elements.single;
        elsewhere(board, add: _boundTo(box.id!));
        await tester.pumpAndSettle();
        elsewhere(
          board,
          change: [changeOf(box, frame: const .fromLTWH(200, 150, 60, 40))],
        );
        await tester.pumpAndSettle();
        same(board, 'with its box');
        if (dragged) {
          board
            ..preview({
              for (final element in board.elements)
                element.id!: copyElement(element, id: element.id, x: 5),
            })
            ..preview(const {});
        }
        final before = reads(.drawing);
        unawaited(board.edit(remove: [box.id!]));
        final atOnce = board.elements.map(_seen).toList();
        await tester.pumpAndSettle();
        same(board, 'without its box');
        expect(atOnce, board.elements.map(_seen));
        expect(reads(.drawing), before);
      },
    );
  }

  testWidgets('a refused language of a Code Block goes back', (tester) async {
    await kit.show(tester, [const CodePart('let x = 1;')]);
    kit.core.refuseNext = 1;
    await tap(tester, find.text('Plain text'));
    await tester.enterText(find.byKey(const Key('language search')), 'type');
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(find.text('TypeScript'), findsNothing);
    expect(find.text('Plain text'), findsOneWidget);
  });

  testWidgets('a Code Block asks for nothing after a key', (tester) async {
    await kit.show(tester, [CodePart('let x = 1;\n' * 50)]);
    final block = tester.state<TextBlockState>(find.byType(CodeBlock));
    final before = reads(.code);
    for (final key in ['a', 'b', 'c']) {
      block.edit(TextEditingValue(text: '$key${block.controller.text}'));
      await tester.pumpAndSettle();
    }
    expect(reads(.code), before);
    kit.change(
      mutation(
        .editText,
        page: kit.page,
        block: kit.blockAt(0),
        at: 0,
        text: 'z',
      ),
    );
    await tester.pumpAndSettle();
    expect(reads(.code), before + 1);
    expect(block.controller.text, startsWith('zcba'));
  });

  testWidgets('a format that changes nothing hides no change made elsewhere', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 0));
    var text = 'Plan';
    for (final during in [true, false, true]) {
      final acknowledged = kit.core.ackGate = Completer<void>();
      editorOf(tester, 0)
        ..select((para: 0, offset: 0), (para: 0, offset: 4))
        ..clearMarks();
      await tester.pump();
      if (!during) {
        acknowledged.complete();
        await tester.pumpAndSettle();
      }
      kit.change(
        mutation(
          .editSection,
          page: kit.page,
          block: kit.blockAt(0),
          edits: [edit(.insert, at: 1, text: 'Our ')],
        ),
      );
      text = 'Our $text';
      if (during) acknowledged.complete();
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).model.paras.single.text, text);
    }
  });

  testWidgets('a comment is read once after it is written', (tester) async {
    await kit.show(tester, [const TextPart('Hello')]);
    final page = kit
        .change(
          mutation(.createPage, area: kit.core.areas.first.id, text: 'Other'),
        )
        .page!;
    final comments = PageComments(kit.workspace, page);
    addTearDown(comments.dispose);
    await tester.pumpAndSettle();
    Future<int> asked(Object? Function() change) async {
      final before = reads(.comments);
      if (change() case final Future<Object?> done) await done;
      await tester.pumpAndSettle();
      expect(
        [for (final comment in comments.shown) comment.text],
        [
          for (final comment in kit.commentsOn(page))
            if (!comment.resolved) comment.text,
        ],
      );
      return reads(.comments) - before;
    }

    final mine = mutation(.addComment, page: page, text: 'Mine');
    expect(await asked(() => comments.write(mine)), 1);
    final first = comments.shown.single;
    expect(await asked(() => comments.change(first.id, 'Mine')), 0);
    expect(await asked(() => kit.comment(page, 'Theirs')), 1);
    expect(await asked(() => comments.change(first.id, 'Mine too')), 1);
    expect(await asked(() => kit.comment(page, 'Theirs again')), 1);
    expect(await asked(() => comments.resolve(first)), 1);
    expect(
      await asked(() {
        final written = comments.write(mine);
        kit.comment(page, 'Theirs too');
        return written;
      }),
      lessThanOrEqualTo(2),
    );
    kit.core.refuseNext = 1;
    await asked(() => comments.write(mine));
    await asked(() => kit.comment(page, 'After a refused one'));
  });

  testWidgets('the Blocks of a Page are read once after one is added', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Hello')]);
    final views = kit.workspace.currentPage.value!;
    final before = reads(.views);
    await views.duplicateBlock(views.at(0)!);
    await tester.pumpAndSettle();
    expect(views.count, 2);
    expect(reads(.views), before + 1);
  });

  for (var seed = 0; seed < 12; seed++) {
    testWidgets('two writers of a whiteboard end with what is stored, $seed', (
      tester,
    ) async {
      final random = Random(seed);
      double spot() => 20.0 + random.nextInt(300);
      T pick<T>(List<T> from) => from[random.nextInt(from.length)];
      await kit.show(tester, [
        WhiteboardPart([_stroke(20, 20), _box(80, 80)]),
      ]);
      final board = kit.boardOf(tester);
      final box = stored(board).elements.last.id!;
      elsewhere(board, add: _boundTo(box));
      await tester.pumpAndSettle();
      final edits = <Future<void>>[];
      for (var step = 0; step < 60; step++) {
        final mine = board.elements.where(isStored).toList();
        final theirs = stored(board).elements;
        final common = [
          for (final element in mine)
            if (theirs.any((known) => known.id == element.id)) element,
        ];
        switch (random.nextInt(12)) {
          case 0 || 1:
            final added = _stroke(spot(), spot());
            edits.add(
              board.edit(
                add: [added, if (random.nextBool()) _box(spot(), spot())],
              ),
            );
            expect(
              board.elements.where((known) => known.seed == added.seed),
              hasLength(1),
            );
          case 2 when common.isNotEmpty:
            final moved = pick(common);
            edits.add(
              board.edit(
                change: [
                  changeOf(moved, frame: .fromLTWH(spot(), spot(), 50, 50)),
                ],
              ),
            );
          case 3 when common.length > 3:
            edits.add(board.edit(remove: [pick(common).id!]));
          case 4:
            edits.add(board.toggleStyle());
          case 5:
            elsewhere(board, add: [_stroke(spot(), spot())]);
          case 6 when theirs.length > 3:
            elsewhere(board, remove: [pick(theirs).id!]);
          case 7 when theirs.isNotEmpty:
            elsewhere(
              board,
              change: [
                changeOf(
                  pick(theirs),
                  frame: .fromLTWH(spot(), spot(), 30, 30),
                ),
              ],
            );
          case 8:
            if (kit.core.ackGate case final gate?) {
              gate.complete();
              kit.core.ackGate = null;
            } else {
              kit.core.ackGate = Completer();
            }
          case 9:
            if (kit.core.deferredKinds.isEmpty) {
              kit.core.deferReads(.drawing);
            } else {
              kit.core.resumeReads();
            }
          case 10:
            kit.core.refuseNext = 1;
          case 11:
            for (final known in theirs.where((known) => known.id == box)) {
              elsewhere(
                board,
                change: [
                  changeOf(known, frame: .fromLTWH(spot(), spot(), 60, 40)),
                ],
              );
            }
          default:
            break;
        }
        if (random.nextBool()) await tester.pump();
      }
      kit.core.ackGate?.complete();
      kit.core.ackGate = null;
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      await edits.wait;
      await tester.pumpAndSettle();
      same(board, 'seed $seed');
      expect(board.style, stored(board).style);
    });

    for (final refusing in [false, true]) {
      testWidgets(
        'two writers of a Code Block ${refusing ? 'end with what is stored although writes are refused' : 'lose no key'}, $seed',
        (tester) async {
          final random = Random(seed);
          await kit.show(tester, [const CodePart('--\n')]);
          final block = tester.state<TextBlockState>(find.byType(CodeBlock));
          String core() => kit.codeText(kit.blockAt(0));
          final typed = <String>[];
          final theirs = <String>[];
          void check() {
            for (final line in typed) {
              expect(
                block.controller.text,
                contains(line),
                reason: 'seed $seed',
              );
            }
          }

          for (var step = 0; step < 60; step++) {
            switch (random.nextInt(refusing ? 6 : 5)) {
              case 0 || 1:
                final line = 'mine$step.\n';
                final text = block.controller.text;
                final at = refusing ? 0 : random.nextInt(typed.length + 1);
                var offset = 0;
                for (var skip = 0; skip < at; skip++) {
                  offset = text.indexOf('\n', offset) + 1;
                }
                if (!refusing) typed.add(line);
                block.edit(
                  TextEditingValue(
                    text: text.replaceRange(offset, offset, line),
                    selection: .collapsed(offset: offset + line.length),
                  ),
                );
              case 2:
                final line = 'theirs$step.\n';
                theirs.add(line);
                kit.change(
                  mutation(
                    .editText,
                    page: kit.page,
                    block: kit.blockAt(0),
                    at: core().length,
                    text: line,
                  ),
                );
              case 3:
                if (kit.core.ackGate case final gate?) {
                  gate.complete();
                  kit.core.ackGate = null;
                } else {
                  kit.core.ackGate = Completer();
                }
              case 4:
                if (kit.core.deferredKinds.isEmpty) {
                  kit.core.deferReads(.code);
                } else {
                  kit.core.resumeReads();
                }
              case 5:
                kit.core.refuseNext = 1;
            }
            if (random.nextBool()) await tester.pump();
            check();
          }
          kit.core.ackGate?.complete();
          kit.core.ackGate = null;
          kit.core.resumeReads();
          await tester.pumpAndSettle();
          check();
          expect(block.controller.text, core(), reason: 'seed $seed');
          for (final line in theirs) {
            expect(core(), contains(line));
          }
        },
      );
    }
  }
}
