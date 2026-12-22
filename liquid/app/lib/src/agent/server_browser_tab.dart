import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_defaults.dart';
import '../browser/browser_engine.dart';
import '../browser/browser_failure.dart';
import '../browser/browser_files.dart';
import '../browser/select_menu_keys.dart';
import '../browser/server_input.dart';
import '../browser/server_tabs.dart';
import '../browser/server_view.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/browser.dart';
import '../session/backend.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'browser_device_frame.dart';
import 'browser_device_toolbar.dart';
import 'browser_page_cards.dart';
import 'browser_tab.dart' show FocusBrowserAddressIntent;
import 'browser_toolbar.dart';
import 'browser_unreachable.dart';
import 'browser_zoom.dart';

const serverTakeControl = 'Take control to use the page.';
const openOnThisComputer = 'Open on this computer';

typedef PageOpener = VoidCallback? Function(Uri url);

const filesNotSent =
    'The files were not sent: you no longer control the page, or it no longer '
    'asks for them.';

const signInNotOffered = 'This page needs a sign-in Liquid does not offer.';

class ServerBrowserTab extends StatefulWidget {
  const ServerBrowserTab({
    super.key,
    required this.session,
    required this.tab,
    required this.onMoveHere,
    required this.onError,
    required this.onInfo,
    required this.onPopup,
    required this.opener,
    this.onFloat,
    this.decode = decodeFrame,
    this.defaults = const BrowserDefaults(),
  });

  final BrowserDefaults defaults;
  final SessionBackend session;
  final BridgeServerBrowserTab tab;
  final VoidCallback onMoveHere;
  final ValueChanged<String> onError;
  final ValueChanged<String> onInfo;
  final ValueChanged<String> onPopup;
  final PageOpener opener;
  final VoidCallback? onFloat;
  final FrameDecoder decode;

  @override
  State<ServerBrowserTab> createState() => _ServerBrowserTabState();
}

class _ServerBrowserTabState extends State<ServerBrowserTab> {
  late ServerView _view = _open();
  final _address = TextEditingController();
  final _focus = FocusNode(debugLabel: 'server browser address');
  final _pageFocus = FocusNode(debugLabel: 'server browser page');

  ServerView _open() => ServerView(
    widget.session,
    widget.tab.tab,
    decode: widget.decode,
    onPopup: (tab) => widget.onPopup(tab),
  )..fillsBox = deviceViewport(widget.tab.viewport) == null;

  @override
  void initState() {
    super.initState();
    _focus.addListener(_showAddress);
    _showAddress();
  }

  @override
  void didUpdateWidget(ServerBrowserTab old) {
    super.didUpdateWidget(old);
    if (old.tab.tab != widget.tab.tab) {
      _view.dispose();
      _view = _open();
    }
    _view.fillsBox = deviceViewport(widget.tab.viewport) == null;
    _showAddress();
  }

  @override
  void dispose() {
    _view.dispose();
    _address.dispose();
    _focus.dispose();
    _pageFocus.dispose();
    super.dispose();
  }

  void _showAddress() {
    if (!_focus.hasFocus) _address.text = widget.tab.url ?? '';
  }

  void _focusAddress() {
    if (!_view.inControl) return;
    _focus.requestFocus();
    _address.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _address.text.length,
    );
  }

  KeyEventResult _leaveAddress(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.escape) {
      return KeyEventResult.ignored;
    }
    _pageFocus.requestFocus();
    return KeyEventResult.handled;
  }

  void _zoom(int by) =>
      _adjust(zoomFactor: zoomStep(widget.tab.zoomFactor ?? 1.0, by));

  void _reload() => _view.inControl
      ? _view.send({'type': 'reload'})
      : _adjust(hardReload: true);

  void _adjust({
    String? colorScheme,
    double? zoomFactor,
    bool hardReload = false,
    String? clear,
  }) => unawaited(
    widget.session
        .browserAdjust(
          widget.tab.tab,
          colorScheme: colorScheme,
          zoomFactor: zoomFactor,
          hardReload: hardReload,
          clear: clear,
        )
        .catchError(
          (Object error) =>
              widget.onError('Unable to change the browser tab: $error'),
        ),
  );

  void _resize(BridgeBrowserViewport viewport) => unawaited(
    widget.session
        .browserResize(widget.tab.tab, viewport)
        .catchError(
          (Object error) =>
              widget.onError('Unable to resize browser viewport: $error'),
        ),
  );

  void _toggleDeviceToolbar(Size body) {
    final viewport = deviceViewport(widget.tab.viewport);
    _resize(
      serverViewport(
        viewport == null
            ? widget.defaults.viewport ?? responsiveDeviceViewport(body)
            : null,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final tab = widget.tab;
    final viewport = deviceViewport(tab.viewport);
    final loading = tab.state == BridgeServerBrowserTabState.loading;
    final zoom = tab.zoomFactor ?? 1.0;
    final appearance = BrowserAppearance.values.asNameMap()[tab.colorScheme];
    return ListenableBuilder(
      listenable: _view,
      builder: (context, _) {
        final control = _view.inControl;
        void send(Map<String, Object?> message) => _view.send(message);
        return Actions(
          actions: {
            FocusBrowserAddressIntent:
                CallbackAction<FocusBrowserAddressIntent>(
                  onInvoke: (_) => _focusAddress(),
                ),
          },
          child: CallbackShortcuts(
            bindings: {
              ...Fixed.browserZoomIn.bind([() => _zoom(1), () => _zoom(1)]),
              ...Fixed.browserZoomOut.bind([() => _zoom(-1)]),
              ...Fixed.browserResetZoom.bind([() => _zoom(0)]),
              if (tab.url != null) ...Fixed.browserReload.bind([_reload]),
            },
            child: LayoutBuilder(
              builder: (context, box) => Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  browserToolbar(
                    context,
                    prefix: 'server browser',
                    loading: loading,
                    locked: control ? null : serverTakeControl,
                    back: tab.canGoBack
                        ? () => send({'type': 'history', 'delta': -1})
                        : null,
                    forward: tab.canGoForward
                        ? () => send({'type': 'history', 'delta': 1})
                        : null,
                    refresh: () =>
                        send({'type': loading ? 'stopLoading' : 'reload'}),
                    address: _address,
                    focus: _focus,
                    onError: widget.onError,
                    search: widget.defaults.searchTemplate,
                    onKeyEvent: _leaveAddress,
                    navigate: (url) {
                      _view.send({'type': 'navigate', 'url': url.toString()});
                      _pageFocus.requestFocus();
                    },
                    actions: [
                      if (widget.onFloat case final float?)
                        LiquidIconButton(
                          key: const Key('server browser float'),
                          icon: LucideIcons.pictureInPicture2,
                          tooltip: 'Float preview over chat',
                          onPressed: float,
                        ),
                    ],
                    entries: (choose) => [
                      MenuRow(
                        label: 'Hard reload',
                        onTap: () => choose(() => _adjust(hardReload: true)),
                      ),
                      MenuRow(
                        key: const Key('server browser move here'),
                        label: openOnThisComputer,
                        disabledReason: openPageFirst,
                        onTap: tab.url == null
                            ? null
                            : () => choose(widget.onMoveHere),
                      ),
                      ...browserDisplayMenu(
                        choose,
                        showDevice: viewport != null,
                        toggleDevice: () => _toggleDeviceToolbar(box.biggest),
                        appearance: appearance ?? BrowserAppearance.system,
                        onAppearance: (choice) =>
                            _adjust(colorScheme: choice.name),
                        zoom: ZoomRow(
                          zoom: zoom,
                          enabled: true,
                          onZoom: (by) =>
                              _adjust(zoomFactor: zoomStep(zoom, by)),
                        ),
                        clearCookies: () => _adjust(clear: 'cookies'),
                        clearCache: () => _adjust(clear: 'cache'),
                      ),
                    ],
                  ),
                  ServerControlStrip(view: _view),
                  if (viewport != null)
                    BrowserDeviceToolbar(
                      key: ValueKey(tab.tab),
                      viewport: viewport,
                      onChanged: (next) => _resize(serverViewport(next)),
                    ),
                  Expanded(
                    child: ServerPageView(
                      view: _view,
                      tab: tab,
                      focus: _pageFocus,
                      onReload: _reload,
                      onError: widget.onError,
                      onInfo: widget.onInfo,
                      opener: widget.opener,
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

class ServerFloatingView extends StatefulWidget {
  const ServerFloatingView({
    super.key,
    required this.session,
    required this.tab,
    required this.onError,
    required this.onInfo,
    required this.onPopup,
    required this.opener,
    this.decode = decodeFrame,
  });

  final SessionBackend session;
  final BridgeServerBrowserTab tab;
  final ValueChanged<String> onError;
  final ValueChanged<String> onInfo;
  final ValueChanged<String> onPopup;
  final PageOpener opener;
  final FrameDecoder decode;

  @override
  State<ServerFloatingView> createState() => _ServerFloatingViewState();
}

class _ServerFloatingViewState extends State<ServerFloatingView> {
  late final _view = ServerView(
    widget.session,
    widget.tab.tab,
    decode: widget.decode,
    onPopup: (tab) => widget.onPopup(tab),
  )..fillsBox = false;

  void _reload() {
    if (_view.inControl) {
      _view.send({'type': 'reload'});
      return;
    }
    unawaited(
      widget.session
          .browserAdjust(widget.tab.tab, hardReload: true)
          .catchError(
            (Object error) =>
                widget.onError('Unable to change the browser tab: $error'),
          ),
    );
  }

  @override
  void dispose() {
    _view.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: context.ws.card,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: ServerPageView(
            view: _view,
            tab: widget.tab,
            onReload: _reload,
            onError: widget.onError,
            onInfo: widget.onInfo,
            opener: widget.opener,
          ),
        ),
        ServerControlStrip(view: _view, bottom: true),
      ],
    ),
  );
}

class ServerControlStrip extends StatelessWidget {
  const ServerControlStrip({
    super.key,
    required this.view,
    this.bottom = false,
  });

  final ServerView view;
  final bool bottom;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final side = BorderSide(color: ws.border);
    return ListenableBuilder(
      listenable: view,
      builder: (context, _) {
        final control = view.control;
        return Container(
          height: 32,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          decoration: BoxDecoration(
            border: bottom ? Border(top: side) : Border(bottom: side),
          ),
          child: Row(
            children: [
              Expanded(
                child: Semantics(
                  liveRegion: true,
                  child: Text(
                    view.status,
                    key: const Key('server browser status'),
                    overflow: TextOverflow.ellipsis,
                    style: smallStyle(ws.textMuted),
                  ),
                ),
              ),
              if (control?.canOperate == true)
                SecondaryButton(
                  key: const Key('server browser control'),
                  label: view.inControl ? 'Release control' : 'Take control',
                  disabledReason: 'Another viewer has control.',
                  onPressed:
                      control?.controller == ServerController.anotherViewer
                      ? null
                      : view.toggleControl,
                ),
            ],
          ),
        );
      },
    );
  }
}

class ServerPageView extends StatefulWidget {
  const ServerPageView({
    super.key,
    required this.view,
    required this.tab,
    this.focus,
    required this.onReload,
    required this.onError,
    required this.onInfo,
    required this.opener,
  });

  final ServerView view;
  final BridgeServerBrowserTab tab;
  final FocusNode? focus;
  final VoidCallback onReload;
  final ValueChanged<String> onError;
  final ValueChanged<String> onInfo;
  final PageOpener opener;

  @override
  State<ServerPageView> createState() => _ServerPageViewState();
}

class _ServerPageViewState extends State<ServerPageView> {
  late final _own = widget.focus == null
      ? FocusNode(debugLabel: 'server browser page')
      : null;
  final _menu = SelectMenuKeys();
  final _mouse = MouseState();
  final _dialogText = TextEditingController();
  ServerDialog? _shownDialog;
  Size _box = Size.zero;

  ServerView get _view => widget.view;
  FocusNode get _focus => widget.focus ?? _own!;

  @override
  void dispose() {
    _own?.dispose();
    _dialogText.dispose();
    super.dispose();
  }

  void _pointer(PointerEvent event) {
    if (!_view.inControl) return;
    if (event is PointerDownEvent) _focus.requestFocus();
    final at = _view.pageOffset(
      event.localPosition,
      _box,
      dragging:
          event is! PointerDownEvent &&
          (event.buttons != 0 ||
              event is PointerUpEvent ||
              event is PointerCancelEvent),
    );
    if (at == null) return;
    final delta = switch (event) {
      PointerScrollEvent(:final scrollDelta) => scrollDelta,
      PointerPanZoomUpdateEvent(:final localPanDelta) => -localPanDelta,
      _ => null,
    };
    if (delta != null) {
      _view.send(wheelMessage(at, delta, modifiers: pressedModifiers()));
      return;
    }
    _view.send(_mouse.event(event, at, modifiers: pressedModifiers()));
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (!_view.inControl) return KeyEventResult.ignored;
    if (_menu.handles(event, _view)) {
      setState(() {});
      return KeyEventResult.handled;
    }
    final modifiers = pressedModifiers();
    if (event is KeyDownEvent &&
        event.logicalKey == LogicalKeyboardKey.escape &&
        modifiers & 8 != 0) {
      _focus.unfocus();
      return KeyEventResult.handled;
    }
    final command = modifiers & 6 != 0;
    if (command && event.logicalKey == LogicalKeyboardKey.keyV) {
      if (event is KeyDownEvent) unawaited(_paste());
      return KeyEventResult.handled;
    }
    if (command && _panelKeys.contains(event.logicalKey)) {
      return KeyEventResult.ignored;
    }
    final message = keyMessage(event, modifiers: modifiers);
    if (message != null) _view.send(message);
    return command ? KeyEventResult.ignored : KeyEventResult.handled;
  }

  Future<void> _save(ServerDownload download) async {
    try {
      final path = await _view.save(download);
      if (path != null) widget.onInfo('Saved to $path');
    } on Object catch (error) {
      widget.onError('Could not save ${download.name}: $error');
    }
  }

  Future<void> _choose(ServerFileChooser asked) async {
    try {
      final paths = await BrowserFiles.pick(
        multiple: asked.multiple,
        accept: asked.accept,
      );
      if (paths.isEmpty || await _view.answerChooser(asked, paths)) return;
      widget.onError(filesNotSent);
    } on Object catch (error) {
      widget.onError('Could not send the files to the page: $error');
    }
  }

  Future<void> _refuse(ServerFileChooser asked) async {
    try {
      await _view.answerChooser(asked, const []);
    } on Object catch (error) {
      widget.onError('Could not answer the page: $error');
    }
  }

  Widget? _failure() {
    final tab = widget.tab;
    final url = Uri.tryParse(tab.url ?? '');
    if (tab.state != BridgeServerBrowserTabState.failed || url == null) {
      return null;
    }
    if (tab.download case final file?) {
      final download = (id: file.id, name: file.name);
      return BrowserFileNotShown(
        url: url,
        name: file.name,
        onOpen: widget.opener(url),
        onDownload: _view.saving(download)
            ? null
            : () => unawaited(_save(download)),
      );
    }
    return BrowserUnreachable(
      url: url,
      failure: serverFailureOf(tab.failureCode ?? 0, tab.failure ?? ''),
      onReload: widget.onReload,
    );
  }

  Future<void> _paste() async {
    final text = (await Clipboard.getData(Clipboard.kTextPlain))?.text;
    if (text != null && text.isNotEmpty) {
      _view.send({'type': 'text', 'text': text});
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final ratio = MediaQuery.devicePixelRatioOf(context);
    return ListenableBuilder(
      listenable: _view,
      builder: (context, _) => LayoutBuilder(
        builder: (context, box) {
          _box = box.biggest;
          final size = box.biggest;
          WidgetsBinding.instance.addPostFrameCallback(
            (_) => _view.show(size, ratio),
          );
          final pointer = _view.pointer;
          final cursorAt = pointer == null
              ? null
              : _view.boxOffset(pointer.at, size);
          final failure = _failure();
          final problem = switch (_view.problem) {
            ServerNotDrawing() when failure != null => null,
            final problem => problem,
          };
          final chooser = _view.inControl ? _view.chooser : null;
          final dialog = _view.control?.dialog;
          final menu = _view.selectMenu;
          return Stack(
            clipBehavior: Clip.hardEdge,
            children: [
              Positioned.fill(
                child: Focus(
                  focusNode: _focus,
                  onKeyEvent: _key,
                  child: Listener(
                    onPointerDown: _pointer,
                    onPointerMove: _pointer,
                    onPointerUp: _pointer,
                    onPointerHover: _pointer,
                    onPointerSignal: _pointer,
                    onPointerPanZoomUpdate: _pointer,
                    child: Semantics(
                      label: 'Browser page',
                      hint: 'Press Shift+Escape to leave the browser page.',
                      child: RawImage(
                        key: const Key('server browser frame'),
                        image: _view.frame,
                        fit: BoxFit.contain,
                      ),
                    ),
                  ),
                ),
              ),
              if (cursorAt != null &&
                  _view.control?.controller != ServerController.you)
                AgentCursor(
                  key: const Key('agent cursor'),
                  at: cursorAt,
                  sequence: pointer!.sequence,
                  click: pointer.click,
                ),
              if (failure != null) Positioned.fill(child: failure),
              if (problem != null && problem is! ServerGone)
                Positioned.fill(
                  child: ColoredBox(
                    color: ws.card,
                    child: Center(
                      child: Semantics(
                        liveRegion: true,
                        child: _problem(context, problem),
                      ),
                    ),
                  ),
                ),
              if (_view.inControl && _view.downloads.isNotEmpty)
                Positioned(
                  left: WsMetrics.space2,
                  right: WsMetrics.space2,
                  bottom: WsMetrics.space2,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: WsMetrics.space2,
                    children: [
                      for (final download in _view.downloads)
                        DownloadCard(
                          key: ValueKey(download.id),
                          text: 'Downloaded ${download.name}',
                          saving: _view.saving(download),
                          onSave: () => unawaited(_save(download)),
                          onClose: () => _view.dropDownload(download),
                        ),
                    ],
                  ),
                ),
              if (chooser != null)
                Positioned(
                  left: WsMetrics.space2,
                  right: WsMetrics.space2,
                  top: WsMetrics.space2,
                  child: FileChooserCard(
                    chooser: chooser,
                    busy: _view.uploading,
                    onCancel: () => unawaited(_refuse(chooser)),
                    onChoose: () => unawaited(_choose(chooser)),
                  ),
                ),
              if (dialog != null)
                Positioned(
                  left: WsMetrics.space2,
                  right: WsMetrics.space2,
                  top: WsMetrics.space2,
                  child: _dialog(context, dialog),
                ),
              if (menu != null && _view.inControl)
                _selectMenu(context, menu, size),
            ],
          );
        },
      ),
    );
  }

  Widget _problem(BuildContext context, ServerProblem problem) {
    final ws = context.ws;
    final muted = TextStyle(color: ws.textMuted);
    return Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: switch (problem) {
          ServerNotDrawing() => [
            Text(serverNotDrawing, textAlign: TextAlign.center, style: muted),
          ],
          ServerRefused() => [
            Text('Browser connection was refused.', style: muted),
            SecondaryButton(label: 'Reconnect', onPressed: _view.retry),
          ],
          ServerHostSetup(:final text, :final command) => [
            Text(text, textAlign: TextAlign.center, style: muted),
            SelectableText(
              command,
              style: TextStyle(fontFamily: 'monospace', color: ws.text),
            ),
            SecondaryButton(label: 'Try again', onPressed: _view.retry),
          ],
          ServerGone() => const [],
        },
      ),
    );
  }

  Widget _dialog(BuildContext context, ServerDialog dialog) {
    final ws = context.ws;
    if (dialog != _shownDialog) {
      _shownDialog = dialog;
      _dialogText.text = dialog.type == 'prompt' ? dialog.defaultValue : '';
    }
    final url = Uri.tryParse(widget.tab.url ?? '');
    final signIn = dialog.type == 'auth';
    final open = signIn && url != null ? widget.opener(url) : null;
    return PageCard(
      label: 'Browser dialog',
      text: dialog.message,
      body: [
        if (!_view.inControl)
          Text('Take control to respond.', style: smallStyle(ws.textMuted))
        else if (signIn && open == null)
          Text(signInNotOffered, style: smallStyle(ws.textMuted))
        else if (dialog.type == 'prompt')
          TextField(
            key: const Key('server browser dialog response'),
            controller: _dialogText,
            decoration: const InputDecoration(hintText: 'Dialog response'),
          ),
      ],
      actions: [
        if (_view.inControl) ...[
          SecondaryButton(
            label: 'Dismiss',
            onPressed: () => _view.answer(accept: false),
          ),
          if (open != null)
            PrimaryButton(label: 'Open in browser', onPressed: open),
          if (!signIn)
            PrimaryButton(
              label: 'Accept',
              onPressed: () =>
                  _view.answer(accept: true, text: _dialogText.text),
            ),
        ],
      ],
    );
  }

  Widget _selectMenu(BuildContext context, ServerSelectMenu menu, Size size) {
    final ws = context.ws;
    final anchor = _view.boxOffset(menu.rect.bottomLeft, size) ?? Offset.zero;
    final left = math.min(anchor.dx, math.max(0.0, size.width - 220));
    return Positioned(
      left: left,
      top: anchor.dy,
      width: 220,
      child: TapRegion(
        onTapOutside: (_) => _view.closeSelectMenu(),
        child: Semantics(
          label: 'Page select options',
          child: Container(
            constraints: BoxConstraints(
              maxHeight: math.max(80, size.height - anchor.dy),
            ),
            decoration: floatingBox(ws),
            child: ListView(
              shrinkWrap: true,
              padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
              children: [
                for (final (index, option) in menu.options.indexed)
                  _option(ws, option, index, menu),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _option(
    WsPalette ws,
    ServerOption option,
    int index,
    ServerSelectMenu menu,
  ) {
    final marked = index == _menu.markedIn(menu);
    final row = InkWell(
      canRequestFocus: false,
      onTap: option.disabled ? null : () => _view.choose(index),
      child: Container(
        color: marked ? ws.surface : null,
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space3,
          vertical: WsMetrics.space1,
        ),
        child: Text(
          option.label,
          style: TextStyle(
            color: option.disabled ? ws.textMuted : ws.text,
            fontWeight: index == menu.selected ? WsMetrics.fwSemibold : null,
          ),
        ),
      ),
    );
    return Semantics(
      selected: marked,
      child: marked
          ? _InView(key: ValueKey((menu.id, index)), child: row)
          : row,
    );
  }
}

class _InView extends StatefulWidget {
  const _InView({super.key, required this.child});

  final Widget child;

  @override
  State<_InView> createState() => _InViewState();
}

class _InViewState extends State<_InView> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(Scrollable.ensureVisible(context));
    });
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

final _panelKeys = {
  LogicalKeyboardKey.keyL,
  LogicalKeyboardKey.keyR,
  LogicalKeyboardKey.equal,
  LogicalKeyboardKey.add,
  LogicalKeyboardKey.minus,
  LogicalKeyboardKey.digit0,
};

const _cursorSize = 20.0;
const _recent = Duration(milliseconds: 700);

class AgentCursor extends StatefulWidget {
  const AgentCursor({
    super.key,
    required this.at,
    required this.sequence,
    required this.click,
  });

  final Offset at;
  final int sequence;
  final bool click;

  @override
  State<AgentCursor> createState() => _AgentCursorState();
}

class _AgentCursorState extends State<AgentCursor> {
  Timer? _settle;
  var _recentMove = true;

  @override
  void initState() {
    super.initState();
    _restart();
  }

  @override
  void didUpdateWidget(AgentCursor old) {
    super.didUpdateWidget(old);
    if (old.sequence != widget.sequence) _restart();
  }

  void _restart() {
    _settle?.cancel();
    _recentMove = true;
    _settle = Timer(_recent, () => setState(() => _recentMove = false));
  }

  @override
  void dispose() {
    _settle?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final still = MediaQuery.disableAnimationsOf(context);
    final duration = still ? Duration.zero : const Duration(milliseconds: 150);
    return AnimatedPositioned(
      duration: duration,
      curve: Curves.easeOut,
      left: widget.at.dx - 2,
      top: widget.at.dy - 2,
      child: IgnorePointer(
        child: AnimatedOpacity(
          duration: duration,
          curve: Curves.easeOut,
          opacity: _recentMove ? 1 : 0.35,
          child: SizedBox.square(
            dimension: _cursorSize,
            child: Stack(
              clipBehavior: Clip.none,
              children: [
                if (widget.click && !still)
                  Positioned(
                    left: 2,
                    top: 2,
                    child: _Ping(key: ValueKey(widget.sequence)),
                  ),
                CustomPaint(
                  size: const Size.square(_cursorSize),
                  painter: _CursorPainter(ws.card, ws.accent),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _Ping extends StatelessWidget {
  const _Ping({super.key});

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(begin: 0, end: 1),
    duration: const Duration(milliseconds: 1000),
    builder: (context, value, _) => Opacity(
      opacity: 1 - value,
      child: Transform.scale(
        scale: 1 + value,
        child: Container(
          width: 16,
          height: 16,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: context.ws.accent.withValues(alpha: 0.25),
          ),
        ),
      ),
    ),
  );
}

class _CursorPainter extends CustomPainter {
  const _CursorPainter(this.fill, this.stroke);

  final Color fill;
  final Color stroke;

  @override
  void paint(Canvas canvas, Size size) {
    final scale = size.width / 24;
    final path = Path()
      ..moveTo(4.3, 4.3)
      ..lineTo(20.66, 11)
      ..lineTo(14.5, 13.06)
      ..lineTo(13.06, 14.5)
      ..lineTo(11, 20.66)
      ..close();
    canvas
      ..save()
      ..scale(scale);
    canvas.drawShadow(path, Colors.black, 1.5, false);
    canvas.drawPath(path, Paint()..color = fill);
    canvas.drawPath(
      path,
      Paint()
        ..color = stroke
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2
        ..strokeJoin = StrokeJoin.round,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(_CursorPainter old) =>
      old.fill != fill || old.stroke != stroke;
}
