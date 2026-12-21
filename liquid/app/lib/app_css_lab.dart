import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart'
    show ExternalLibrary;

import 'src/rust/api/app_lab.dart';
import 'src/rust/api/workspace.dart';
import 'src/rust/frb_generated.dart';
import 'src/theme/theme.dart';
import 'src/workspace/app_block.dart';
import 'src/workspace/css/css_box.dart';
import 'src/workspace/css/css_view.dart';
import 'src/workspace/page_views.dart';
import 'src/workspace/workspace_state.dart';

const _binary = {'png', 'jpg', 'jpeg', 'gif', 'webp', 'ttf', 'otf'};

final _env = Platform.environment;

String _want(String name, String fallback) => _env['LAB_$name'] ?? fallback;

Map<String, String> _files(String folder) {
  final root = Directory(folder);
  return {
    for (final entry in root.listSync(recursive: true).whereType<File>())
      if (!entry.path.split('/').last.startsWith('.') &&
          !entry.path.endsWith('.md'))
        entry.path.substring(
          root.path.length + 1,
        ): _binary.contains(entry.path.split('.').last.toLowerCase())
            ? base64Encode(entry.readAsBytesSync())
            : entry.readAsStringSync(),
  };
}

Never _stop(String message, [int code = 1]) {
  (code == 0 ? stdout : stderr).writeln(message);
  exit(code);
}

final _boundary = GlobalKey();
final _page = ScrollController();

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  Timer(Duration(seconds: int.parse(_want('LIMIT', '90'))), () {
    _stop('the lab ran out of time');
  });
  final stem = RustLib.kDefaultExternalLibraryLoaderConfig.stem;
  await RustLib.init(
    externalLibrary: ExternalLibrary.open(
      '@executable_path/../Frameworks/$stem.framework/$stem',
    ),
  );
  final folder = Directory.systemTemp.createTempSync('liquid-app-lab-');
  try {
    await _run(folder);
  } on Object catch (error, stack) {
    stderr.writeln('$error\n$stack');
    exitCode = 1;
  }
  folder.deleteSync(recursive: true);
  exit(exitCode);
}

Future<void> _run(Directory folder) async {
  final workspace = await openLab(dir: folder.path);
  final state = WorkspaceState(workspace);
  final open = (await state.start())!;
  final sources = _env['LAB_APP']!.split(',');
  final count = int.parse(_want('COUNT', '1'));
  final files = [for (final source in sources) _files(source)];
  final watch = Stopwatch()..start();
  final blocks = <String>[];
  for (var index = 0; index < count; index++) {
    final held = files[index % files.length];
    final block = await addLabApp(
      workspace: workspace,
      page: open.page,
      name: sources[index % sources.length].split('/').last,
      files: jsonEncode(held),
    );
    blocks.add(block);
    if (RegExp(r'\bseed\s*:').hasMatch(held['app.ts'] ?? '')) {
      await workspace.runAppAction(
        page: open.page,
        block: block,
        action: 'seed',
        args: '{}',
      );
    }
  }
  stdout.writeln('created $count in ${watch.elapsedMilliseconds} ms');
  final themes = _want('THEME', 'light').split(',');
  final width = double.parse(_want('WIDTH', '760'));
  for (final theme in themes) {
    await _show(state, open.page, theme, width);
    switch (_want('MODE', 'render')) {
      case 'measure':
        await _measure(state);
      default:
        await _shoot(theme, themes.length > 1);
    }
  }
}

Future<void> _show(
  WorkspaceState state,
  String page,
  String theme,
  double width,
) async {
  final views = PageViews(state, page);
  final answer = await state.read(
    query(BridgeQueryKind.views, page: page, start: 0, limit: 100),
  );
  final brightness = theme == 'dark' ? Brightness.dark : Brightness.light;
  final header = _want('HEADER', '1') == '1';
  final blocks = [
    for (final view in answer.views)
      if (view.kind == BridgeBlockKind.app) view,
  ];
  runApp(
    MaterialApp(
      key: ValueKey(theme),
      debugShowCheckedModeBanner: false,
      theme: liquidTheme(brightness),
      home: Builder(
        builder: (context) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(disableAnimations: _want('REDUCED', '0') == '1'),
          child: Scaffold(
            body: SingleChildScrollView(
              controller: _page,
              child: Align(
                alignment: Alignment.topLeft,
                child: RepaintBoundary(
                  key: _boundary,
                  child: Builder(
                    builder: (context) => ColoredBox(
                      color: Theme.of(context).scaffoldBackgroundColor,
                      child: SizedBox(
                        width: width + (header ? 32 : 0),
                        child: Padding(
                          padding: EdgeInsets.all(header ? 16 : 0),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              for (final view in blocks)
                                AppBlock(views: views, view: view),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

List<CssViewState> _states() {
  final found = <CssViewState>[];
  void visit(Element element) {
    if (element is StatefulElement && element.state is CssViewState) {
      found.add(element.state as CssViewState);
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement!.visitChildren(visit);
  return found;
}

String? _error() {
  String? found;
  void visit(Element element) {
    if (element.widget case Text(:final data?) when data.startsWith('“')) {
      found = data;
    }
    element.visitChildren(visit);
  }

  WidgetsBinding.instance.rootElement!.visitChildren(visit);
  return found;
}

Future<void> _ready() async {
  for (var tries = 0; tries < 400; tries++) {
    await Future<void>.delayed(const Duration(milliseconds: 25));
    if (_error() case final error?) _stop('The App failed: $error');
    final states = _states();
    if (states.isNotEmpty &&
        states.every((state) => state.scene.root != null)) {
      return;
    }
  }
  _stop('The App never drew');
}

Future<void> _act() async {
  for (final step in _want('DO', '').split(';').where((s) => s.isNotEmpty)) {
    final [name, ...rest] = step.trim().split(':');
    final arg = rest.join(':');
    final state = _states().first;
    if (name == 'wait') {
      await Future<void>.delayed(
        Duration(milliseconds: (double.parse(arg) * 1000).round()),
      );
      continue;
    }
    if (name == 'key') {
      final parts = arg.split('*');
      for (var i = 0; i < int.parse(parts.elementAtOrNull(1) ?? '1'); i++) {
        final box = state.scene.root!.all
            .where((box) => box.handler('onKeyDown') != null)
            .first;
        state.widget.app.send(box.handler('onKeyDown')!, {
          'key': parts[0] == 'Space' ? ' ' : parts[0],
          'repeat': false,
        });
        await Future<void>.delayed(const Duration(milliseconds: 40));
      }
      continue;
    }
    bool acts(Box box) =>
        box.handler('onClick') != null || box.handler('onPointerDown') != null;
    String said(Box box) =>
        '${box.props['aria-label'] ?? [for (final text in box.children.where((child) => child.isText)) text.pieces!.map((piece) => piece.text).join()].join()}'
            .trim();
    final all = state.scene.root!.all.where((box) => !box.isText).toList();
    final target = arg.startsWith('.')
        ? all.where(acts).elementAtOrNull(int.parse(arg.substring(1)))
        : all.where((box) => said(box) == arg && acts(box)).firstOrNull ??
              all.where((box) => said(box) == arg).firstOrNull;
    if (target == null) _stop('LAB_DO found no element for $step');
    Offset place() =>
        state.toScreen(target.global + target.size.center(Offset.zero));
    _page.jumpTo(
      (_page.offset + place().dy - 200).clamp(
        0,
        _page.position.maxScrollExtent,
      ),
    );
    await WidgetsBinding.instance.endOfFrame;
    final at = place();
    final binding = GestureBinding.instance;
    if (name == 'hover' || name == 'click') {
      binding.handlePointerEvent(
        PointerHoverEvent(position: at, kind: PointerDeviceKind.mouse),
      );
    }
    if (name == 'click') {
      binding
        ..handlePointerEvent(
          PointerDownEvent(
            position: at,
            kind: PointerDeviceKind.mouse,
            buttons: kPrimaryButton,
          ),
        )
        ..handlePointerEvent(
          PointerUpEvent(position: at, kind: PointerDeviceKind.mouse),
        );
    }
    await Future<void>.delayed(const Duration(milliseconds: 150));
  }
}

Future<void> _shoot(String theme, bool several) async {
  await _ready();
  await Future<void>.delayed(
    Duration(milliseconds: (double.parse(_want('WAIT', '0.8')) * 1000).round()),
  );
  await _act();
  if (_error() case final error?) _stop('The App failed: $error');
  if (_env['LAB_SPEAK'] != null) await _speak();
  await WidgetsBinding.instance.endOfFrame;
  final boundary =
      _boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  final image = await boundary.toImage(
    pixelRatio: double.parse(_want('SCALE', '2')),
  );
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  final out = _env['LAB_OUT']!;
  final path = several ? out.replaceFirst('.png', '-$theme.png') : out;
  File(path)
    ..parent.createSync(recursive: true)
    ..writeAsBytesSync(bytes!.buffer.asUint8List());
  stdout.writeln('wrote $path (${image.width} × ${image.height})');
  for (final state in _states()) {
    final problems = overflows(state);
    if (problems.isNotEmpty) stdout.writeln(problems);
  }
}

String overflows(CssViewState state) {
  final root = state.scene.root!;
  final wide = [
    for (final box in root.all)
      if (!box.isText &&
          !box.shape &&
          box.node >= 0 &&
          box.style.position != 'absolute' &&
          box.global.dx + box.size.width > root.size.width + 1)
        '<${box.tag} class="${box.props['className'] ?? ''}">',
  ];
  return wide.isEmpty ? '' : 'wider than the App: ${wide.take(5).join(', ')}';
}

double _percentile(List<double> sorted, double share) =>
    sorted[((sorted.length - 1) * share).round()];

Future<void> _speak() async {
  final handle = SemanticsBinding.instance.ensureSemantics();
  for (final state in _states()) {
    state.refresh();
  }
  await Future<void>.delayed(const Duration(milliseconds: 300));
  void visit(SemanticsNode node) {
    final data = node.getSemanticsData();
    final flags = data.flagsCollection;
    final role = [
      if (flags.isButton) 'button',
      if (flags.isHeader) 'heading',
      if (flags.isImage) 'image',
      if (flags.isTextField) 'text field',
      if (data.hasAction(ui.SemanticsAction.tap)) 'can be pressed',
    ].join(', ');
    if (data.label.isNotEmpty || role.isNotEmpty) {
      stdout.writeln('said: ${data.label} ${data.hint} ${data.value} [$role]');
    }
    node
        .debugListChildrenInOrder(DebugSemanticsDumpOrder.traversalOrder)
        .forEach(visit);
  }

  for (final view in RendererBinding.instance.renderViews) {
    if (view.owner?.semanticsOwner?.rootSemanticsNode case final root?) {
      visit(root);
    }
  }
  handle.dispose();
}

Map<String, Object> _spread(List<double> values) {
  if (values.isEmpty) return {'n': 0};
  final sorted = [...values]..sort();
  double round(double value) => (value * 100).round() / 100;
  return {
    'n': sorted.length,
    'p50': round(_percentile(sorted, 0.5)),
    'p95': round(_percentile(sorted, 0.95)),
    'max': round(sorted.last),
    'over16.7': round(
      100 * sorted.where((value) => value > 16.7).length / sorted.length,
    ),
  };
}

Future<void> _measure(WorkspaceState state) async {
  final opened = Stopwatch()..start();
  await _ready();
  await WidgetsBinding.instance.endOfFrame;
  final first = opened.elapsedMicroseconds / 1000;
  await Future<void>.delayed(const Duration(milliseconds: 1500));
  final timings = <FrameTiming>[];
  void record(List<FrameTiming> list) => timings.addAll(list);
  final views = _states();
  final before = [for (final view in views) view.frames];
  SchedulerBinding.instance.addTimingsCallback(record);
  final watch = Stopwatch()..start();
  await Future<void>.delayed(
    Duration(seconds: int.parse(_want('SECONDS', '8'))),
  );
  final seconds = watch.elapsedMicroseconds / 1e6;
  SchedulerBinding.instance.removeTimingsCallback(record);
  final drawn = [
    for (final (index, view) in views.indexed) view.frames - before[index],
  ];
  final hovers = <double>[];
  final app = views.first.widget.app;
  for (var turn = 0; turn < 30; turn++) {
    final done = Completer<void>();
    void arrived() {
      if (!done.isCompleted) done.complete();
    }

    app.addListener(arrived);
    final one = Stopwatch()..start();
    views.first.restyleNow();
    await done.future.timeout(const Duration(seconds: 2), onTimeout: () {});
    hovers.add(one.elapsedMicroseconds / 1000);
    app.removeListener(arrived);
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
  final presses = <double>[];
  final several =
      views.first.scene.root!.all
          .where((box) => box.handler('onClick') != null)
          .length >
      1;
  for (var turn = 0; several && turn < 30; turn++) {
    final done = Completer<void>();
    void arrived() {
      if (!done.isCompleted) done.complete();
    }

    app.addListener(arrived);
    final box = views.first.scene.root!.all
        .where((box) => box.handler('onClick') != null)
        .elementAt(turn.isEven ? 1 : 0);
    final one = Stopwatch()..start();
    app.send(box.handler('onClick')!, const {});
    await done.future.timeout(const Duration(seconds: 1), onTimeout: () {});
    await WidgetsBinding.instance.endOfFrame;
    presses.add(one.elapsedMicroseconds / 1000);
    app.removeListener(arrived);
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
  double ms(Duration duration) => duration.inMicroseconds / 1000;
  stdout.writeln(
    'measured ${jsonEncode({
      'firstDrawMs': first.round(),
      'nodes': views.first.scene.root!.all.length,
      'fps': (timings.length / seconds).round(),
      'build': _spread([for (final t in timings) ms(t.buildDuration)]),
      'raster': _spread([for (final t in timings) ms(t.rasterDuration)]),
      'canvasFps': [for (final count in drawn) (count / seconds).round()],
      'restyleRoundTrip': _spread(hovers),
      'pressToFrame': _spread(presses),
      'residentMiB': ProcessInfo.currentRss ~/ (1 << 20),
    })}',
  );
  if (_env['LAB_HOLD'] case final hold?) {
    stdout.writeln('holding pid $pid');
    await Future<void>.delayed(Duration(seconds: int.parse(hold)));
  }
}
