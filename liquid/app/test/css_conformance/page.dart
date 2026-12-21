import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_geometry.dart';
import 'package:liquid/src/workspace/css/css_input.dart';
import 'package:liquid/src/workspace/css/css_render.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import '../css_kit.dart';
import 'cases.dart';
import 'worker.dart';

const _tall = 3000.0;
const _screen = 600.0;
const _key = Key('page');

Map<String, String> filesOf(Case item) {
  final whole = '${item.css}${item.view}';
  String text(String path) => File(path).readAsStringSync();
  return {
    for (final (name, path) in const [
      ('Ahem.ttf', '$folder/Ahem.ttf'),
      ('photo.png', '$folder/photo.png'),
      ('liquid-serif-bold.ttf', 'assets/fonts/liquid-serif-bold.ttf'),
      ('excalifont.ttf', 'assets/fonts/excalifont.ttf'),
    ])
      if (name == 'Ahem.ttf' || whole.contains(name))
        name: base64Encode(File(path).readAsBytesSync()),
    if (whole.contains('icon.svg')) 'icon.svg': text('$folder/icon.svg'),
    'app.ts':
        'import { app } from "liquid:app";\n'
        'export default app({ tables: {}, queries: {}, actions: {} });',
    'ui.tsx':
        'import "./styles.css";\n'
        'export default function View() { return (${item.view}); }',
    'styles.css': '${text('$folder/base.css')}\n${item.css}',
  };
}

final class CasePage {
  CasePage(
    this.tester,
    this.worker,
    this.item,
    this.width, {
    required this.dark,
  });

  final WidgetTester tester;
  final AppWorker worker;
  final Case item;
  final double width;
  final bool dark;

  final _workspace = CssWorkspace();
  String? refusal;
  TestGesture? _mouse;
  late final _app = AppView(
    _workspace,
    page: 'p',
    block: 'b',
    refused: (message) => refusal = message,
  );

  CssViewState get _state => tester.state(find.byType(CssView));

  Iterable<Box> get _boxes => _state.scene.root!.all;

  CssInput get _input => tester.widget<SceneView>(find.byType(SceneView)).input;

  Future<void> open(Map<String, String> files) async {
    _workspace.files.addAll(files);
    _workspace.answer = (handler, value) async =>
        _arrive(await worker.render('dispatch', [handler, value]));
    _app.open();
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = Size(width, _tall);
    addTearDown(tester.view.reset);
    final first = await tester.runAsync(
      () => worker.ask({'op': 'open_view', 'view': 1}),
    );
    _arrive(first!);
    await tester.pumpWidget(
      MaterialApp(
        key: UniqueKey(),
        theme: liquidTheme(dark ? Brightness.dark : Brightness.light),
        home: MediaQuery(
          data: MediaQueryData(
            size: Size(width, _screen),
            disableAnimations: item.options.containsKey('reduced'),
          ),
          child: Material(
            child: RepaintBoundary(
              key: _key,
              child: ColoredBox(
                color: Colors.white,
                child: Align(
                  alignment: Alignment.topLeft,
                  child: SizedBox(
                    width: width,
                    child: CssView(app: _app),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await _quiet();
  }

  Future<void> close() async {
    await _mouse?.removePointer();
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(() => worker.ask({'op': 'close_view', 'view': 1}));
    _app.dispose();
  }

  void _arrive(Answer answer) {
    if (answer['status'] != 'value') {
      refusal = jsonEncode(answer);
      return;
    }
    final value = answer['value'] as Answer?;
    if (value == null || value['type'] == 'same') return;
    _workspace.views.add(
      BridgeAppView(kind: BridgeAppViewKind.tree, text: jsonEncode(value)),
    );
  }

  Future<void> _quiet() async {
    for (var turn = 0; turn < 60; turn++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 8)),
      );
      await tester.pump();
      refusal ??= _app.error;
      if (refusal != null) return;
      final drawn = _state.scene.root != null && !_state.scene.relayout;
      if (turn > 2 && worker.idle && drawn) return;
    }
    refusal = 'the App never came to rest';
  }

  Box _pick(String selector) {
    final tags = RegExp(r'<(\w+)([^>]*?)/?>').allMatches(item.view).toList();
    final id = tags.indexWhere((tag) {
      final names = RegExp('className="([^"]*)"').firstMatch(tag[2]!)?[1];
      return names != null && names.split(' ').contains(selector.substring(1));
    });
    return _boxes.firstWhere((box) => box.id == id + 1);
  }

  Rect _bounds(Box box, [Rect? inner]) => MatrixUtils.transformRect(
    _placed(_state.scene.root!, box),
    inner ?? Offset.zero & box.size,
  );

  Future<void> settle() async {
    final options = item.options;
    if (options['scroll']?.split(',') case [final selector, final top]) {
      _input.scroll(_pick(selector), Offset(0, double.parse(top)));
      await _quiet();
    }
    if (options['hover'] ?? options['active'] case final selector?) {
      final mouse = _mouse = await tester.createGesture(
        kind: PointerDeviceKind.mouse,
      );
      await mouse.addPointer(location: Offset(width - 1, _tall - 1));
      await mouse.moveTo(_bounds(_pick(selector)).center);
      await _quiet();
      if (options.containsKey('active')) {
        await mouse.down(_bounds(_pick(selector)).center);
        await _quiet();
      }
    }
    if (options['focus'] case final selector?) {
      await tester.sendKeyEvent(LogicalKeyboardKey.shiftLeft);
      _input.focusOf(_pick(selector)).requestFocus();
      await tester.pump();
      await _quiet();
    }
  }

  Future<List<Snapshot>> snapshots() async {
    final start = _state.scene.now;
    final made = <Snapshot>[];
    for (final time in item.times) {
      if (time != null) {
        _state.scene.step(start + time / 1000);
        await tester.pump();
      }
      made.add((
        head: '$width${dark ? ' dark' : ''}${time == null ? '' : ' at=$time'}',
        elements: _elements(),
        paint: item.step == null ? null : await _paint(item.step!),
      ));
    }
    return made;
  }

  List<Drawn> _elements() {
    final boxes = {
      for (final box in _boxes)
        if (box.id != null) box.id!: box,
    };
    final flat = Set<Box>.identity()
      ..addAll(_boxes.expand((box) => box.inlines));
    final words = _Words(_bounds);
    _boxes.where((box) => box.isText && !box.shape).forEach(words.read);
    final made = <Drawn>[];
    void visit(Map<String, Object?> node) {
      final box = boxes[node['id']];
      final tag = node['type']! as String;
      made.add((
        name: tag,
        box: box == null
            ? null
            : flat.contains(box)
            ? words.spans[box]
            : _bounds(box),
        lines: words.lines[box] ?? const [],
      ));
      if (const {'svg', 'select', 'img'}.contains(tag)) return;
      for (final child in (node['children'] as List? ?? const [])) {
        if (child case {'id': int(), 'type': final String type}
            when type != 'br' && !type.startsWith(':')) {
          visit(child as Map<String, Object?>);
        }
      }
    }

    final page = _app.tree!['children']! as List;
    visit(page.cast<Map<String, Object?>>().firstWhere((n) => n['id'] == 1));
    return made;
  }

  Future<List<List<int?>>> _paint(double step) async {
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(_key),
    );
    final high = math.max(1, _state.scene.root!.size.height.ceil());
    final (bytes, wide) = (await tester.runAsync(() async {
      final image = await boundary.toImage();
      if (Platform.environment['CSS_PICTURES'] case final folder?) {
        final png = await image.toByteData(format: ui.ImageByteFormat.png);
        File('$folder/${item.topic}-${item.name}.png')
            .writeAsBytesSync(png!.buffer.asUint8List());
      }
      final data = (await image.toByteData())!;
      final width = image.width;
      image.dispose();
      return (data, width);
    }))!;
    return [
      for (var y = step / 2; y < high; y += step)
        [
          for (var x = step / 2; x < wide; x += step)
            bytes.getUint32((y.toInt() * wide + x.toInt()) * 4) >> 8,
        ],
    ];
  }
}

Matrix4 _placed(Box root, Box box) {
  final owners = <Box>[];
  for (Box? up = box.owner; up != null; up = up.anchor?.owner) {
    if (identical(up, root)) break;
    owners.add(up);
  }
  final matrix = Matrix4.identity();
  var from = Offset.zero;
  for (final owner in owners.reversed) {
    final by = owner.global - from + stuck(owner);
    from = owner.global;
    matrix.translateByDouble(by.dx, by.dy, 0, 1);
    if (boxMatrix(owner) case final own?) matrix.multiply(own);
  }
  final by = box.global - from;
  return matrix..translateByDouble(by.dx, by.dy, 0, 1);
}

final class _Words {
  _Words(this.bounds);

  final Rect Function(Box box, [Rect? inner]) bounds;
  final lines = Map<Box, List<Rect>>.identity();
  final spans = Map<Box, Rect>.identity();

  void read(Box text) {
    var at = 0;
    for (final piece in text.pieces!) {
      if (piece.atomic) {
        _span(piece.box!.parent, text, bounds(piece.box!));
      } else {
        for (final word in RegExp(r'\S+').allMatches(piece.text)) {
          final places = text.painter!.getBoxesForSelection(
            TextSelection(
              baseOffset: at + word.start,
              extentOffset: at + word.end,
            ),
          );
          for (final place in places) {
            final rect = bounds(text, place.toRect());
            _span(piece.box, text, rect);
            _add(lines.putIfAbsent(piece.box ?? text.parent!, () => []), rect);
          }
        }
      }
      at += piece.text.length;
    }
  }

  void _add(List<Rect> held, Rect rect) {
    final last = held.lastOrNull;
    if (last != null &&
        (last.top - rect.top).abs() < 1 &&
        rect.left >= last.left) {
      held.last = Rect.fromLTRB(last.left, last.top, rect.right, last.bottom);
    } else {
      held.add(rect);
    }
  }

  void _span(Box? inner, Box text, Rect rect) {
    for (var up = inner; up != null && up != text.parent; up = up.parent) {
      spans[up] = spans[up]?.expandToInclude(rect) ?? rect;
    }
  }
}
