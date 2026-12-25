import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/css/css_value.dart';
import 'package:liquid/src/workspace/css/css_view.dart';
import 'package:liquid/src/workspace/render/render_stage.dart';

import 'app_lab_workspace.dart';

const _lab = MethodChannel('trial/lab');
const _pages = MethodChannel('trial/app-page');
const _story =
    'This Page holds text Sections and Apps. The text is only here to give the '
    'Page its usual length, so scrolling moves the same way a person sees it. ';

typedef Json = Map<String, Object?>;

final class TrialApp(final String folder, final LabWorkspace link) {
  late final view = AppView(link, page: '', block: '', refused: stderr.writeln);
  final shown = Completer<double>();
  final key = GlobalKey();
  final page = GlobalKey<SealedAppState>();
  static final clock = Stopwatch()..start();
  double tree = 0;
}

Future<void> trial() async {
  AwakeBinding();
  _pages.setMethodCallHandler((call) async {
    final said = call.arguments as Map;
    SealedAppState.open[said['id']]?.heard((said['said'] as Map).cast());
  });
  final stage = GlobalKey<_StageState>();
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
  final _after = FocusNode(debugLabel: 'after');
  final _text = TextEditingController(text: 'Text');
  var _apps = <TrialApp>[];
  var _sealed = false;
  var _full = false;
  var _dark = false;
  var _size = 1.0;
  SemanticsHandle? _semantics;
  final _shortcuts = <String>[];

  Future<Object?> act(Json asked) async {
    switch (asked['do']) {
      case 'open':
        final folders = (asked['apps']! as List).cast<String>();
        _sealed = asked['sealed']! as bool;
        TrialApp.clock.reset();
        final apps = [
          for (final folder in folders)
            TrialApp(folder, await LabWorkspace.start(folder, page: _sealed)),
        ];
        setState(() {
          _full = asked['full'] == true;
          _apps = apps;
        });
        return await Future.wait([for (final app in apps) app.shown.future])
            .timeout(const Duration(seconds: 40));
      case 'close':
        final gone = _apps;
        setState(() => _apps = []);
        await WidgetsBinding.instance.endOfFrame;
        for (final app in gone) {
          app.link.stop();
        }
        _scroll.jumpTo(0);
      case 'dark':
        setState(() => _dark = asked['on']! as bool);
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
      case 'state':
        return {
          'scroll': _scroll.hasClients ? _scroll.offset : 0,
          'most': _scroll.hasClients ? _scroll.position.maxScrollExtent : 0,
          'focus': _focused(),
          'shortcuts': _shortcuts,
          'text': _text.text,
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
        };
      case 'focus':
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
        final page = _apps[asked['app'] as int? ?? 0].page.currentState!;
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
        final page = _apps.first.page.currentState!;
        final times = <double>[];
        for (var round = 0; round < 8; round++) {
          watch.reset();
          await page.run('return text.length', {'text': text});
          times.add(watch.elapsedMicroseconds / 1000);
        }
        watch.reset();
        await page.run('page.take(text)', {'text': text});
        return {
          'bytes': text.length,
          'decoded in Dart': decoded,
          'carried': times,
          'carried and placed': watch.elapsedMicroseconds / 1000,
        };
      case 'refused':
        return _apps.first.page.currentState!.call<Object>('refused');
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
        ? SealedApp(key: app.page, app: app, height: height)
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
        width: 760,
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
              _app(app, null),
              Text(_story * 3),
            ],
            TextField(focusNode: _after),
            Text(_story * 30),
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
    if (widget.app.view.error case final error?) stderr.writeln(error);
    if (view != null && view.scene.root != null && !view.loading) {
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

class const SealedApp({
  super.key,
  required final TrialApp app,
  final double? height,
}) extends StatefulWidget {
  @override
  State<SealedApp> createState() => SealedAppState();
}

class SealedAppState() extends State<SealedApp> {
  static final open = <int, SealedAppState>{};
  static var _next = 1;
  static Future<String>? _script;
  static Future<String> get script => _script ??= () async {
    final [page, controls, css] = await Future.wait([
      for (final name in ['app_page.js', 'app_controls.js', 'app_page.css'])
        rootBundle.loadString('assets/previews/$name'),
    ]);
    return '$page\n$controls\nconst CONTROLS = ${jsonEncode(css)};';
  }();

  late final _focus = FocusNode(debugLabel: 'app', onKeyEvent: _key);
  final _waiting = <String>[];
  final int id = _next++;
  StreamSubscription<BridgeAppView>? _stream;
  ScrollPosition? _scroll;
  Json? _around;
  var _loaded = false;
  var _made = false;
  var _taken = false;
  double _high = 40;
  Object? _view;

  Future<T?> call<T>(String method, [Json args = const {}]) =>
      _pages.invokeMethod<T>(method, {'id': id, ...args});

  Future<Object?> run(String code, [Json values = const {}]) =>
      call<Object>('run', {'code': code, 'values': values});

  KeyEventResult _key(FocusNode _, KeyEvent event) => KeyEventResult.ignored;

  @override
  void initState() {
    super.initState();
    open[id] = this;
    _stream = widget.app.link.openAppView(view: 0, page: '', block: '').listen((
      event,
    ) {
      if (event.kind != .tree) return stderr.writeln(event.text);
      _loaded ? _take(event.text) : _waiting.add(event.text);
    });
  }

  void _take(String text) => unawaited(
    run('page.take(text)', {'text': text}).then((_) {
      if (!widget.app.shown.isCompleted) {
        widget.app.shown.complete(TrialApp.clock.elapsedMicroseconds / 1000);
      }
    }),
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final next = Scrollable.maybeOf(context)?.position;
    if (next != _scroll) {
      _scroll?.removeListener(_seen);
      _scroll = next?..addListener(_seen);
    }
    final media = MediaQuery.of(context);
    final ws = context.ws;
    final around = {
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
    };
    if (_around == null) {
      _around = around;
      unawaited(_open(media.size.height));
    } else if (jsonEncode(around) != jsonEncode(_around)) {
      _around = around;
      unawaited(call<void>('look', {'dark': around['dark']}));
      if (_loaded) unawaited(run('page.around(next)', {'next': around}));
    }
  }

  Future<void> _open(double height) async {
    await call<void>('open', {
      'options': jsonEncode({'height': height, 'around': _around}),
      'script': await script,
      'full': widget.height != null,
    });
    await call<void>('look', {'dark': _around!['dark']});
    if (mounted) setState(() => _made = true);
  }

  void heard(Json said) {
    switch (said['type']) {
      case 'loaded':
        _loaded = true;
        _waiting
          ..forEach(_take)
          ..clear();
        _seen();
      case 'send':
        unawaited(
          widget.app.link.sendAppEvent(
            view: 0,
            handlerId: (said['handler']! as num).toInt(),
            value: said['value']! as String,
          ),
        );
      case 'height' when widget.height == null:
        final next = (said['height']! as num).toDouble();
        setState(() => _high = next.clamp(1, 20000));
        WidgetsBinding.instance.addPostFrameCallback((_) => _seen());
      case 'asset':
        unawaited(_asset(said['name']! as String));
      case 'leave':
        _taken = false;
        final back = said['back'] == true;
        unawaited(call<void>('leave'));
        back ? _focus.previousFocus() : _focus.nextFocus();
      case 'taken':
        _taken = true;
        _focus.requestFocus();
      case 'wheel':
        final by = (said['by']! as num).toDouble();
        if (_scroll case final at?) {
          at.jumpTo(
            (at.pixels + by).clamp(at.minScrollExtent, at.maxScrollExtent),
          );
        }
      case 'escape':
        context.findAncestorStateOfType<_StageState>()?._note('escape');
      case 'visit' || 'failed' || 'fault' || 'ended':
        stderr.writeln(jsonEncode(said));
    }
  }

  Future<void> _asset(String name) async {
    final link = widget.app.link;
    final font = name.contains(RegExp(r'\.(ttf|otf|woff2?)$'));
    final bytes = font
        ? (await link.appFonts(
            page: '',
            block: '',
            files: [name],
            held: const [],
          )).fonts.firstOrNull
        : (await link.appPicture(page: '', block: '', path: name))?.bytes;
    if (bytes == null || !mounted) return;
    final kind = font ? 'font/ttf' : 'image/${name.split('.').last}';
    await run('page.asset(name, text, kind)', {
      'name': name,
      'text': base64Encode(bytes),
      'kind': kind,
    });
  }

  void _seen() {
    if (!mounted || !_loaded) return;
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.hasSize) return;
    final port = RenderAbstractViewport.maybeOf(box) as RenderBox?;
    var top = 0.0;
    var height = box.size.height;
    if (port != null) {
      top = -box.localToGlobal(.zero, ancestor: port).dy;
      height = port.size.height;
    }
    final seen = top < box.size.height && top + height > 0;
    unawaited(
      run('page.seen(seen, top, height)', {
        'seen': seen,
        'top': top,
        'height': height,
      }),
    );
    if (widget.height == null) {
      unawaited(call<void>('window', {'height': height, 'whole': _high}));
    }
  }

  void _focused(bool on) {
    if (!on) {
      if (_taken) unawaited(call<void>('leave'));
      _taken = false;
      return;
    }
    if (_taken) return;
    _taken = true;
    final back = HardwareKeyboard.instance.isShiftPressed;
    unawaited(call<void>('enter', {'back': back}));
  }

  @override
  void dispose() {
    open.remove(id);
    _scroll?.removeListener(_seen);
    unawaited(_stream?.cancel());
    unawaited(call<void>('close'));
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _focus,
    onFocusChange: _focused,
    child: SizedBox(
      height: widget.height ?? _high,
      child: _made
          ? _view as Widget? ??
                (_view = ExcludeFocus(
                  child: AppKitView(
                    viewType: 'trial/app-page',
                    creationParams: id,
                    creationParamsCodec: const StandardMessageCodec(),
                  ),
                ))
          : null,
    ),
  );
}
