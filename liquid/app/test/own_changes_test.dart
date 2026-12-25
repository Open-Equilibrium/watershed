import 'dart:async';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_binding.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/comments.dart';
import 'package:liquid/src/workspace/text_block.dart';

import 'comments_kit.dart';
import 'core_kit.dart';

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
      final edits = <Future<void>>[];
      for (var step = 0; step < 60; step++) {
        final mine = board.elements.where(isStored).toList();
        final theirs = stored(board).elements;
        final common = [
          for (final element in mine)
            if (theirs.any((known) => known.id == element.id)) element,
        ];
        switch (random.nextInt(10)) {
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

    testWidgets('two writers of a Code Block lose no key, $seed', (
      tester,
    ) async {
      final random = Random(seed);
      await kit.show(tester, [const CodePart('--\n')]);
      final block = tester.state<TextBlockState>(find.byType(CodeBlock));
      String core() => kit.codeText(kit.blockAt(0));
      final typed = <String>[];
      final theirs = <String>[];
      void check() {
        for (final line in typed) {
          expect(block.controller.text, contains(line), reason: 'seed $seed');
        }
      }

      for (var step = 0; step < 60; step++) {
        switch (random.nextInt(5)) {
          case 0 || 1:
            final line = 'mine$step.\n';
            final text = block.controller.text;
            final at = random.nextInt(typed.length + 1);
            var offset = 0;
            for (var skip = 0; skip < at; skip++) {
              offset = text.indexOf('\n', offset) + 1;
            }
            typed.add(line);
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
    });
  }
}
