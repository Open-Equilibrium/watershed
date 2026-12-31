import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_value.dart' hide Json;
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/render/render_stage.dart';

import 'app_lab_workspace.dart';
import 'surface/app_held.dart';
import 'surface/app_surface.dart';
import 'surface/app_surface_macos.dart';
import 'surface/app_surface_linux.dart';
import 'surface/app_surface_windows.dart';
import 'surface/app_surface_android.dart';
import 'surface/app_surface_view.dart';

const _lab = MethodChannel('trial/lab');
const _story =
    'This Page holds text Sections and Apps. The text is only here to give the '
    'Page its usual length, so scrolling moves the same way a person sees it. ';

final class TrialApp(final String folder, final LabWorkspace link)
    implements AppLink {
  late final view = AppView(link, page: '', block: '', refused: stderr.writeln);
  final shown = Completer<double>();
  final failure = ValueNotifier<String?>(null);
  final key = GlobalKey();
  static final clock = Stopwatch()..start();
  static final setting = Platform.environment;
  static int _number(String name, int other) =>
      int.tryParse(setting[name] ?? '') ?? other;
  static final AppEngine engine = Platform.isAndroid ? AndroidEngine() : Platform.isWindows ? HostedEngine() : Platform.isLinux ? LinuxEngine() : WebKitEngine();
  static AppSurfaces? surfaces;
  static Future<AppSurfaces> ready() async {
    final [page, controls, rules, css] = await Future.wait([
      for (final name in [
        'app_page.js',
        Platform.isLinux ? 'app_controls_linux.js' : 'app_controls.js',
        Platform.isLinux ? 'app_rules_linux.js' : 'app_rules.js',
        'app_page.css',
      ])
        rootBundle.loadString('assets/previews/$name'),
    ]);
    final extra = Platform.isLinux
        ? await rootBundle.loadString('assets/previews/app_page_linux.css')
        : '';
    final input = Platform.isWindows ? await rootBundle.loadString('assets/previews/app_input.js') : '';
    return surfaces ??= AppSurfaces(
      engine: engine,
      script: '$input\n$page\n$controls\n$rules\nconst CONTROLS = ${jsonEncode(css + extra)};',
      covers: _number('TRIAL_COVERS', 0) == 1,
      ticks: _number('TRIAL_TICKS', Platform.isAndroid ? 1 : 0) == 1,
      limit: _number('TRIAL_LIMIT', 3),
      spares: _number('TRIAL_SPARES', Platform.isMacOS ? 1 : 0),
      near: _number('TRIAL_NEAR', 600).toDouble(),
      guess: _number('TRIAL_GUESS', Platform.isMacOS ? 40 : 400).toDouble(),
      turns: _number('TRIAL_TURNS', 99),
      batch: _number('TRIAL_BATCH', Platform.isLinux ? 2 : 1),
      eager: _number('TRIAL_EAGER', Platform.isAndroid ? 2 : 0),
      rest: _number('TRIAL_REST', 120),
      quick: _number('TRIAL_QUICK', Platform.isMacOS ? 0 : 1) == 1,
      bars: _number('TRIAL_BARS', 0) == 1,
      rules: _number('TRIAL_RULES', 0) == 1,
      ready: _number('TRIAL_READY', 0) == 1,
      noted: _number('TRIAL_MARKS', 0) == 1
          ? (app, name, at) => marks.add([
              name,
              at,
              (app.link as TrialApp).folder.split('/').last,
              app.hashCode,
            ])
          : null,
    );
  }

  AppHeld? held;
  static final marks = <List<Object>>[];
  static void mark(String name) => marks.add([
    name,
    DateTime.now().microsecondsSinceEpoch / 1000,
    '',
    0,
  ]);
  static final heights = <String, double>{};

  WebKitSurface get page => held!.surface! as WebKitSurface;

  @override
  late final trees = link
      .openAppView(view: 0, page: '', block: '')
      .where((event) {
        if (event.kind == .tree) return true;
        if (event.kind == .crashed || !shown.isCompleted) {
          failure.value = event.text;
          if (!shown.isCompleted) shown.completeError(StateError(event.text));
        } else {
          stderr.writeln(event.text);
        }
        return false;
      })
      .map((event) => event.text);

  @override
  void send(int handler, String value) =>
      unawaited(link.sendAppEvent(view: 0, handlerId: handler, value: value));

  @override
  Future<(Uint8List, String)?> asset(String name) async {
    final font = name.contains(RegExp(r'\.(ttf|otf|woff2?)$'));
    final bytes = font
        ? (await link.appFonts(
            page: '',
            block: '',
            files: [name],
            held: const [],
          )).fonts.firstOrNull
        : (await link.appPicture(page: '', block: '', path: name))?.bytes;
    if (bytes == null) return null;
    return (bytes, font ? 'font/ttf' : 'image/${name.split('.').last}');
  }
}

Future<void> trial() async {
  AwakeBinding();
  final stage = GlobalKey<_StageState>();
  if (TrialApp.setting['TRIAL_READY'] == '1') (await TrialApp.ready()).plan();
  runApp(_Stage(key: stage));
  await WidgetsBinding.instance.endOfFrame;
  stdout.writeln(jsonEncode({'ready': true}));
  await for (final line
      in stdin.transform(utf8.decoder).transform(const LineSplitter())) {
    final asked = jsonDecode(line) as Json;
    try {
      final answer = await stage.currentState!.act(asked);
      stdout.writeln(jsonEncode({'answer': answer}));
    } on Object catch (error) {
      stdout.writeln(jsonEncode({'fault': '$error'}));
    }
  }
}

class const _Stage({super.key}) extends StatefulWidget {
  @override
  State<_Stage> createState() => _StageState();
}

class _StageState() extends State<_Stage> {
  final _scroll = ScrollController();
  final _navigator = GlobalKey<NavigatorState>();
  final _before = FocusNode(debugLabel: 'before');
  final _afterText = TextEditingController();
  final _after = FocusNode(debugLabel: 'after');
  final _text = TextEditingController(text: 'Text');
  var _apps = <TrialApp>[];
  var _sealed = false;
  var _full = false;
  var _dark = false;
  var _size = 1.0;
  var _wide = 760.0;
  SemanticsHandle? _semantics;
  final _shortcuts = <String>[];
  final _pointers = <String>[];

  @override
  void initState() {
    super.initState();
    GestureBinding.instance.pointerRouter.addGlobalRoute(
      (event) => _pointers.add('${event.runtimeType} ${event.position}'),
    );
  }

  int? _id(AppSurface? surface) => switch (surface) {
    LinuxSurface(:final id) || AndroidSurface(:final id) || HostedSurface(:final id) => id,
    _ => null,
  };

  Future<Object?> act(Json asked) async {
    switch (asked['do']) {
      case 'open':
        final folders = (asked['apps']! as List).cast<String>();
        _sealed = asked['sealed']! as bool;
        TrialApp.clock.reset();
        TrialApp.marks.clear();
        TrialApp.mark('asked to open');
        final apps = [
          for (final folder in folders)
            TrialApp(folder, await LabWorkspace.start(folder, page: _sealed)),
        ];
        TrialApp.mark('workers started');
        if (_sealed) {
          final surfaces = await TrialApp.ready();
          for (final app in apps) {
            app.held = AppHeld(app, surfaces);
            if (TrialApp.setting['TRIAL_HEIGHTS'] == '1') {
              app.held!.height = TrialApp.heights[app.folder];
            }
          }
        }
        setState(() {
          _full = asked['full'] == true;
          _wide = (asked['wide'] as num? ?? 760).toDouble();
          _apps = asked['more'] == true ? [...apps, ..._apps] : apps;
        });
        return await Future.wait([for (final app in apps) app.shown.future])
            .timeout(const Duration(seconds: 40));
      case 'prepare':
        if (_sealed) return _id(await (await TrialApp.ready()).prepare());
      case 'history':
        return {
          'host': [...HostedEngine.history, ...AndroidEngine.history],
          'stage': TrialApp.marks,
        };
      case 'close':
        final gone = _apps;
        setState(() => _apps = []);
        await WidgetsBinding.instance.endOfFrame;
        for (final app in gone) {
          if (app.held?.height case final tall?) {
            TrialApp.heights[app.folder] = tall;
          }
          app.held?.dispose();
          app.failure.dispose();
          app.link.stop();
        }
        _scroll.jumpTo(0);
      case 'dark':
        setState(() => _dark = asked['on']! as bool);
      case 'width':
        setState(() => _wide = (asked['to']! as num).toDouble());
      case 'size':
        setState(() => _size = (asked['to']! as num).toDouble());
      case 'scroll':
        final to = (asked['to']! as num).toDouble();
        final ms = asked['ms'] as int? ?? 0;
        if (ms == 0) {
          _scroll.jumpTo(to);
        } else {
          await _scroll.animateTo(
            to,
            duration: Duration(milliseconds: ms),
            curve: Curves.linear,
          );
        }
      case 'heights':
        (asked['are']! as Json).forEach(
          (name, tall) => TrialApp.heights[name] = (tall! as num).toDouble(),
        );
      case 'marks':
        return {
          'all': TrialApp.marks,
          'views': [
            for (final app in _apps)
              if (app.held?.live ?? false)
                await app.page.call<Object>('marks'),
          ],
        };
      case 'state':
        return {
          'runtime': HostedEngine.runtime,
          'driver': HostedEngine.driver,
          'ids': [
            for (final app in _apps)
              _id(app.held?.surface),
          ],
          'tall': {for (final app in _apps) app.folder: app.held?.height},
          'scroll': _scroll.hasClients ? _scroll.offset : 0,
          'most': _scroll.hasClients ? _scroll.position.maxScrollExtent : 0,
          'focus': _focused(),
          'shortcuts': _shortcuts,
          'text': _text.text,
          'pageUnchanged': _text.text == 'Text' && _afterText.text.isEmpty,
          'fieldKind': [
            for (final app in _apps)
              if (app.held?.surface case final AndroidSurface surface)
                surface.fieldKind,
          ],
          'pointers': _pointers.reversed.take(4).toList(),
          'servers': [for (final app in _apps) app.link.pid],
          'boxes': [
            for (final app in _apps)
              if (app.key.currentContext?.findRenderObject()
                  case final RenderBox box)
                [
                  box.localToGlobal(.zero).dx,
                  box.localToGlobal(.zero).dy,
                  box.size.width,
                  box.size.height,
                ],
          ],
          'sent': [for (final app in _apps) app.link.sizes],
          'live': [for (final app in _apps) app.held?.live],
          'stills': [for (final app in _apps) app.held?.showsPicture],
          'known': [for (final app in _apps) app.held?.known],
          'moving': TrialApp.surfaces?.moving,
          'times': TrialApp.surfaces?.times,
          'wakes': TrialApp.surfaces?.wakes,
        };
      case 'endRenderer':
        final surface = _apps.first.held?.surface;
        if (surface is LinuxSurface) {
          await surface.call('endRenderer');
        } else if (surface is AndroidSurface) {
          surface.input({'op':'kill'});
        } else if (surface is HostedSurface) {
          surface.input({'op':'kill'});
        } else {
          throw StateError('No live renderer');
        }
      case 'profiles':
        if (Platform.isAndroid) return AndroidEngine.tell<Object>({'op': 'profiles'});
      case 'focus':
        if (asked['at'] == 'outside') {
          FocusManager.instance.primaryFocus?.unfocus();
          await WidgetsBinding.instance.endOfFrame;
          await SystemChannels.textInput.invokeMethod<void>('TextInput.hide');
          return null;
        }
        (asked['at'] == 'after' ? _after : _before).requestFocus();
      case 'dialog':
        unawaited(
          showDialog<void>(
            context: _navigator.currentContext!,
            builder: (context) => const AlertDialog(
              title: Text('Delete this Page?'),
              content: Text('A dialog of Liquid.'),
            ),
          ),
        );
      case 'back':
        _navigator.currentState!.pop();
      case 'semantics':
        _semantics ??= SemanticsBinding.instance.ensureSemantics();
        await Future<void>.delayed(const Duration(milliseconds: 600));
        return _spoken();
      case 'run':
        final page = _apps[asked['app'] as int? ?? 0].page;
        return page.run(asked['code']! as String);
      case 'megabyte':
        final tree = {
          'type': 'main',
          'props': const <String, Object?>{},
          'children': [
            for (var at = 0; at < 2900; at++)
              {
                'type': 'p',
                'props': {'title': 'row $at'},
                'children': ['x' * 320],
              },
          ],
          'css': {
            'version': 999999,
            'turn': 1,
            'styles': const <Object>[],
            'sheets': null,
            'timers': const <Object>[],
          },
        };
        final text = jsonEncode(tree);
        final watch = Stopwatch()..start();
        jsonDecode(text);
        final decoded = watch.elapsedMicroseconds / 1000;
        final page = _apps.first.page;
        final times = <double>[];
        for (var round = 0; round < 8; round++) {
          watch.reset();
          await page.run('return text.length', {'text': text});
          times.add(watch.elapsedMicroseconds / 1000);
        }
        watch.reset();
        await page.run('surface.page().take({ tree: JSON.parse(text) })', {
          'text': text,
        });
        return {
          'bytes': text.length,
          'decoded in Dart': decoded,
          'carried': times,
          'carried and placed': watch.elapsedMicroseconds / 1000,
        };
      case 'refused':
        return _apps.first.page.call<Object>('refused');
      case 'native':
        return _lab.invokeMethod<Object>(
          asked['call']! as String,
          asked['with'],
        );
    }
    return null;
  }

  List<String> _spoken() {
    final lines = <String>[];
    void visit(SemanticsNode node, int depth) {
      final data = node.getSemanticsData();
      final flags = data.flagsCollection;
      final roles = [
        if (flags.isButton) 'button',
        if (flags.isHeader) 'heading',
        if (flags.isImage) 'image',
        if (flags.isTextField) 'text field',
        if (data.role != .none) data.role.name,
        if (data.platformViewId case final id? when id >= 0) 'view $id',
      ].join(', ');
      if (data.label.isNotEmpty || data.value.isNotEmpty || roles.isNotEmpty) {
        lines.add('${' ' * depth}${data.label} | ${data.value} [$roles]');
      }
      for (final child in node.debugListChildrenInOrder(.traversalOrder)) {
        visit(child, depth + 1);
      }
    }

    for (final view in RendererBinding.instance.renderViews) {
      final root = view.owner?.semanticsOwner?.rootSemanticsNode;
      if (root != null) visit(root, 0);
    }
    return lines;
  }

  Widget _app(TrialApp app, double? height) => KeyedSubtree(
    key: app.key,
    child: _sealed
        ? ValueListenableBuilder<String?>(
            valueListenable: app.failure,
            child: _Sealed(app: app, height: height, note: _note),
            builder: (_, message, child) => message == null
                ? child!
                : SizedBox(height: 40, child: Text(message)),
          )
        : _Own(app: app, height: height),
  );

  String _focused() {
    final at = FocusManager.instance.primaryFocus;
    if (at == _before) return 'before';
    if (at == _after) return 'after';
    for (final (index, app) in _apps.indexed) {
      final shown = app.key.currentContext;
      var inside = false;
      at?.context?.visitAncestorElements((above) {
        inside = above == shown;
        return !inside;
      });
      if (inside) return 'app $index';
    }
    return '${at?.context?.widget.runtimeType}';
  }

  void _note(String name) => _shortcuts.add(name);

  @override
  Widget build(BuildContext context) => MaterialApp(
    navigatorKey: _navigator,
    debugShowCheckedModeBanner: false,
    theme: liquidTheme(_dark ? .dark : .light),
    themeAnimationDuration: .zero,
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context).copyWith(textScaler: .linear(_size)),
      child: CallbackShortcuts(
        bindings: {
          for (final key in <LogicalKeyboardKey>[.keyF, .keyK, .keyZ, .keyC])
            SingleActivator(key, meta: true): () =>
                _note('cmd ${key.keyLabel}'),
          const SingleActivator(.escape): () => _note('escape'),
        },
        child: child!,
      ),
    ),
    home: Scaffold(
      body: LayoutBuilder(
        builder: (context, size) => Column(
          children: [
            SizedBox(
              height: 44,
              child: Row(
                children: [
                  const SizedBox(width: 90),
                  const Text('Header of Liquid'),
                  const SizedBox(width: 20),
                  MenuAnchor(
                    menuChildren: [
                      for (var at = 0; at < 8; at++)
                        MenuItemButton(
                          onPressed: () => _note('row $at'),
                          child: Text('A row of a menu $at'),
                        ),
                    ],
                    builder: (_, menu, _) => TextButton(
                      onPressed: menu.open,
                      child: const Text('Menu'),
                    ),
                  ),
                ],
              ),
            ),
            Expanded(
              child: _full && _apps.isNotEmpty
                  ? _sealed
                        ? _app(_apps.first, size.maxHeight - 44)
                        : SingleChildScrollView(
                            controller: _scroll,
                            child: _app(_apps.first, size.maxHeight - 44),
                          )
                  : _page(),
            ),
          ],
        ),
      ),
    ),
  );

  Widget _page() => SingleChildScrollView(
    controller: _scroll,
    child: Center(
      child: SizedBox(
        width: _wide,
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            TextField(focusNode: _before, controller: _text),
            Text(_story * 2),
            for (final app in _apps) ...[
              Row(
                children: [
                  const Icon(LucideIcons.appWindow, size: WsMetrics.iconMd),
                  const SizedBox(width: WsMetrics.space2),
                  Text(app.folder.split('/').last),
                ],
              ),
              if (app.folder == 'marked')
                Stack(
                  clipBehavior: Clip.none,
                  fit: StackFit.passthrough,
                  children: [
                    _app(app, null),
                    const Positioned(
                      top: 0, bottom: 0, left: -12, width: 8,
                      child: ColoredBox(color: Color(0xffbd1f94)),
                    ),
                  ],
                )
              else
                _app(app, null),
              Text(_story * 3),
            ],
            TextField(focusNode: _after, controller: _afterText),
            Text(_story * 60),
          ],
        ),
      ),
    ),
  );
}

class const _Own({required final TrialApp app, final double? height})
    extends StatefulWidget {
  @override
  State<_Own> createState() => _OwnState();
}

class _OwnState() extends State<_Own> {
  @override
  void initState() {
    super.initState();
    widget.app.view.open();
    WidgetsBinding.instance.addPostFrameCallback(_look);
  }

  void _look(Duration _) {
    if (!mounted || widget.app.shown.isCompleted) return;
    final view = viewIn(context as Element);
    if (widget.app.view.error case final error?) return widget.app.shown.completeError(error);
    if (view != null && view.scene.root != null && !view.loading) {
      TrialApp.mark('own engine drew');
      return widget.app.shown.complete(
        TrialApp.clock.elapsedMicroseconds / 1000,
      );
    }
    WidgetsBinding.instance
      ..addPostFrameCallback(_look)
      ..scheduleFrame();
  }

  @override
  void dispose() {
    widget.app.view.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.app.view,
    builder: (_, _) => widget.app.view.tree == null
        ? SizedBox(height: 40, child: Text(widget.app.view.error ?? ''))
        : CssView(
            app: widget.app.view,
            height: widget.height,
            full: widget.height != null,
          ),
  );
}

class const _Sealed({
  required final TrialApp app,
  required final void Function(String name) note,
  final double? height,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final ws = context.ws;
    if (!app.shown.isCompleted) {
      app.held!.addListener(() {
        if (!app.shown.isCompleted && app.held!.drawn) {
          TrialApp.mark('App ready');
          app.shown.complete(TrialApp.clock.elapsedMicroseconds / 1000);
        }
      });
    }
    return AppSurfaceView(
      app: app.held!,
      name: app.folder.split('/').last,
      height: height,
      around: {
        'dark': Theme.of(context).brightness == .dark,
        'reduced': media.disableAnimations,
        'contrast': media.highContrast,
        'inverted': media.invertColors,
        'scale': media.devicePixelRatio,
        'theme': {
          'accent': hexOf(ws.accent),
          'text': hexOf(ws.text),
          'text-muted': hexOf(ws.textMuted),
          'background': hexOf(ws.card),
          'surface': hexOf(ws.surface),
          'border': hexOf(ws.border),
          'success': hexOf(ws.success),
          'warning': hexOf(ws.warning),
          'danger': hexOf(ws.danger),
          'data1': hexOf(ws.data1),
          'data2': hexOf(ws.data2),
          'data3': hexOf(ws.data3),
        },
      },
      onSaid: (said) => said['type'] == 'escape'
          ? note('escape')
          : stderr.writeln(jsonEncode(said)),
    );
  }
}

Future<Future<Object?> Function(Json)> measurement() async {
  final stage = GlobalKey<_StageState>();
  runApp(_Stage(key: stage));
  await WidgetsBinding.instance.endOfFrame;
  return stage.currentState!.act;
}
