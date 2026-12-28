import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_input.dart';
import 'package:liquid/src/workspace/css/css_metered.dart';
import 'package:liquid/src/workspace/css/css_record.dart' as record;
import 'package:liquid/src/workspace/css/css_render.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import '../css_kit.dart';
import 'cases.dart';
import 'drawn.dart';
import 'worker.dart';

const _tall = 3000.0;
const _screen = 600.0;
const _key = Key('page');
const _patience = Duration(seconds: 30);

final _read = <String, Uint8List>{};

AppFiles filesOf(Case item) {
  final whole = '${item.css}${item.view}';
  String text(String path) => File(path).readAsStringSync();
  final bytes = {
    for (final (name, path) in const [
      ('Ahem.ttf', '$folder/Ahem.ttf'),
      ('ahem-kern.ttf', '$folder/ahem-kern.ttf'),
      ('ahem-rtl.ttf', '$folder/ahem-rtl.ttf'),
      ('photo.png', '$folder/photo.png'),
      ('liquid-serif-bold.ttf', 'assets/fonts/liquid-serif-bold.ttf'),
      ('excalifont.ttf', 'assets/fonts/excalifont.ttf'),
      ('lucide.ttf', 'assets/fonts/lucide.ttf'),
    ])
      if (name == 'Ahem.ttf' || whole.contains(name))
        name: _read[path] ??= File(path).readAsBytesSync(),
  };
  final texts = {
    for (final name in const ['icon.svg', 'styled.svg', 'sized.svg'])
      if (whole.contains(name)) name: text('$folder/$name'),
    'app.ts':
        'import { app } from "liquid:app";\n'
        'export default app({ tables: {}, queries: {}, actions: {} });',
    'ui.tsx': item.view.startsWith('import')
        ? item.view
        : 'import { useEffect, useRef, useState } from "liquid:app";\n'
              'import "./styles.css";\n'
              '${item.sheets.isEmpty ? '' : 'import "./${item.sheets.keys.first}";\n'}'
              'export default function View() {\n'
              '  const modal = useRef(null);\n'
              '  useEffect(() => modal.current?.showModal(), []);\n'
              '  const drawing = useRef(null);\n'
              '  const [said, say] = useState("");\n'
              '  useEffect(() => {\n'
              '    const canvas = drawing.current;\n${item.script}\n'
              '  }, []);\n'
              '  return (${_view(item)});\n'
              '}',
    ...item.sheets,
    'styles.css':
        '${text('$folder/base.css')}\n${item.css}\n'
        '* { caret-color: transparent !important; }',
  };
  return (texts: texts, bytes: bytes);
}

String _view(Case item) {
  final view = item.script.isEmpty
      ? item.view
      : item.view.replaceFirst('<canvas', '<canvas ref={drawing}');
  final name = item.options['modal']?.substring(1);
  if (name == null) return view;
  return view.replaceFirst(
    '<dialog className="$name"',
    '<dialog ref={modal} className="$name"',
  );
}

final class CasePage(
  final WidgetTester tester,
  final AppWorker worker,
  final Case item,
  final double width, {
  required final bool dark,
  required final double scale,
  final Widget Function(Widget app)? around,
}) {
  final _workspace = CssWorkspace();
  String? refusal;
  TestGesture? _mouse;
  int _sent = 1;
  int _arrived = 0;
  late final _app = AppView(
    _workspace,
    page: 'p',
    block: 'b',
    refused: (message) => refusal = message,
  );

  CssViewState get _state => tester.state(find.byType(CssOpening));

  Iterable<Box> get _boxes => _state.scene.root!.all;

  CssInput get input => tester.widget<SceneView>(find.byType(SceneView)).input;

  Future<void> open(AppFiles files) async {
    _workspace.pictures.addAll({
      for (final MapEntry(key: name, value: bytes) in files.bytes.entries)
        if (sizeOf(name, bytes) case (final width, final height))
          name: .new(bytes: bytes, width: width, height: height),
    });
    final fonts = await tester.runAsync(
      () => Future.wait([
        for (final MapEntry(key: name, value: bytes) in files.bytes.entries)
          if (name.endsWith('.ttf'))
            AppWorker.font(bytes).then((font) => MapEntry(name, font.bytes)),
      ]),
    );
    final rebuilt = Map.fromEntries(fonts!);
    _workspace.fonts = (names, _) async => BridgeAppFonts(
      key: names.join('/'),
      fonts: [for (final name in names) rebuilt[name]!],
    );
    _workspace.answer = (handler, value) async =>
        _arrive(await _asked(worker.render('dispatch', [handler, value])));
    _app.open();
    tester.view
      ..devicePixelRatio = scale
      ..physicalSize = Size(width, _tall) * scale;
    addTearDown(tester.view.reset);
    final first = await tester.runAsync(
      () => worker.ask({'op': 'open_view', 'view': 1}),
    );
    _arrive(first!);
    await tester.pumpWidget(
      MaterialApp(
        key: UniqueKey(),
        theme: liquidTheme(dark ? .dark : .light),
        home: MediaQuery(
          data: MediaQueryData(
            size: Size(width, _screen),
            devicePixelRatio: scale,
            disableAnimations: item.options.containsKey('reduced'),
          ),
          child: Material(
            child: RepaintBoundary(
              key: _key,
              child: ColoredBox(
                color: Colors.white,
                child: Align(
                  alignment: .topLeft,
                  child: SizedBox(
                    width: width,
                    height: around == null ? null : _screen,
                    child:
                        around?.call(CssView(app: _app)) ?? CssView(app: _app),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await rest();
  }

  Future<void> close() async {
    await _mouse?.removePointer();
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(() => worker.ask({'op': 'close_view', 'view': 1}));
    _app.dispose();
  }

  Future<Answer> _asked(Future<Answer> answer) {
    _sent++;
    return answer;
  }

  void _arrive(Answer answer) {
    _arrived++;
    if (answer['status'] != 'value') {
      refusal = jsonEncode(answer);
      return;
    }
    final value = answer['value'] as Answer?;
    if (value == null || value['type'] == 'same') return;
    final told = value['type'] != 'frame'
        ? relative(value)
        : {
            ...value,
            if (value['tree'] case final Answer tree) 'tree': relative(tree),
          };
    _workspace.views.add(BridgeAppView(kind: .tree, text: jsonEncode(told)));
  }

  Future<void> rest() async {
    final waited = Stopwatch()..start();
    var (turn, still) = (0, 0);
    while (waited.elapsed < _patience) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 8)),
      );
      final arrived = _arrived;
      await tester.pump();
      refusal ??= _app.error;
      if (refusal != null) return;
      final drawn =
          _state.scene.root != null &&
          !_state.scene.relayout &&
          !_state.loading;
      final quiet = drawn && _sent == _arrived && arrived == _arrived;
      still = quiet ? still + 1 : 0;
      if (++turn > 3 && still > 1) return;
    }
    refusal = 'the App never came to rest';
  }

  Iterable<int> _ids(String selector) sync* {
    final tags = RegExp(r'<(\w+)([^>]*?)/?>').allMatches(item.view);
    for (final (index, tag) in tags.indexed) {
      final names = RegExp('className="([^"]*)"').firstMatch(tag[2]!)?[1];
      if (names?.split(' ').contains(selector.substring(1)) ?? false) {
        yield index + 1;
      }
    }
  }

  Box pick(String selector) {
    final id = _ids(selector).first;
    return _boxes.firstWhere((box) => box.id == id);
  }

  int get recorded => [
    for (final box in _state.scene.root?.all ?? const <Box>[])
      for (final made in [?box.record, ...?box.columns?.records.values])
        for (final entry in made.self.followedBy(made.flow))
          if (entry case record.Drawn(:final picture)) Work.of(picture),
  ].fold(0, (sum, weight) => sum + weight);

  Rect bounds(Box box) => boundsOf(_state.scene, box);

  Future<void> settle() async {
    final options = item.options;
    if (options['scroll']?.split(',') case [
      final selector,
      final top,
      ...final across,
    ]) {
      for (final id in _ids(selector)) {
        input.scrolls.to(
          _boxes.firstWhere((box) => box.id == id),
          across.isEmpty ? null : double.parse(across.single) * scale,
          double.parse(top) * scale,
          smooth: false,
        );
        await rest();
      }
    }
    if (options['hover'] ?? options['active'] case final selector?) {
      final mouse = _mouse = await tester.createGesture(kind: .mouse);
      await mouse.addPointer(location: Offset(width - 1, _tall - 1));
      await mouse.moveTo(bounds(pick(selector)).center);
      await rest();
      if (options.containsKey('active')) {
        await mouse.down(bounds(pick(selector)).center);
        await rest();
      }
    }
    if (_state.scene.modal case final modal?) {
      final first = modal.all.skip(1).where(input.focusable).firstOrNull;
      input.focusOf(first ?? modal).requestFocus();
      await tester.pump();
      await rest();
    }
    if (options['focus'] case final selector?) {
      await tester.sendKeyEvent(.shiftLeft);
      input.focusOf(pick(selector)).requestFocus();
      await tester.pump();
      await rest();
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
        head: [
          '$width',
          if (scale != 1) '${scale.toInt()}x',
          if (dark) 'dark',
          if (time != null) 'at=$time',
        ].join(' '),
        elements: drawnOf(_state.scene, _app.tree!),
        paint: item.step == null ? null : await _paint(item.step!, time),
      ));
    }
    return made;
  }

  Future<List<List<int?>>> _paint(double step, num? time) async {
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(_key),
    );
    final high = math.max(1, (_state.scene.root!.size.height / scale).ceil());
    final (bytes, wide) = (await tester.runAsync(() async {
      final image = await boundary.toImage(pixelRatio: scale);
      if (Platform.environment['CSS_PICTURES'] case final folder?) {
        final png = await image.toByteData(format: .png);
        final name = [
          item.topic,
          item.name,
          '${this.width.toInt()}',
          if (dark) 'dark',
          if (time != null) 'at-$time',
          '${scale.toInt()}x',
          'png',
        ].join('.');
        File('$folder/$name').writeAsBytesSync(png!.buffer.asUint8List());
      }
      final data = (await image.toByteData())!;
      final width = image.width;
      image.dispose();
      return (data, width);
    }))!;
    return [
      for (var y = step * scale / 2; y < high * scale; y += step * scale)
        [
          for (var x = step * scale / 2; x < wide; x += step * scale)
            bytes.getUint32((y.toInt() * wide + x.toInt()) * 4) >> 8,
        ],
    ];
  }
}
