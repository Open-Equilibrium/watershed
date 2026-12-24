import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_address.dart';
import '../browser/browser_capture.dart';
import '../browser/browser_defaults.dart';
import '../browser/browser_engine.dart';
import '../browser/browser_history.dart';
import '../browser/browser_pick.dart';
import '../browser/browser_viewport.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/details.dart';
import '../session/backend.dart';
import '../shortcuts/keymap.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/document_find.dart';
import 'browser_annotation_box.dart';
import 'browser_capture_toast.dart';
import 'browser_device_frame.dart';
import 'browser_device_toolbar.dart';
import 'browser_dialog_card.dart';
import 'browser_empty.dart';
import 'browser_page_cards.dart';
import 'browser_unreachable.dart';
import 'browser_toolbar.dart';
import 'browser_zoom.dart';

const _noSession =
    "A localhost address runs on another agent host, which can't open without its thread.";

void _closeOn(SessionBackend relay) =>
    unawaited(relay.previewClose().catchError((Object _) {}));

const _moveHint =
    'Opening it in the agent host’s browser, which reaches its network';

const browserInspectHint =
    "Inspect this page from Safari's Develop menu. Turn the menu on in "
    'Safari Settings › Advanced.';

void _endPickLater(BrowserPage page) =>
    unawaited(Future.microtask(page.cancelPick));

class const FocusBrowserAddressIntent() extends Intent;

class const BrowserTab({
  super.key,
  required final BrowserPage page,
  required final bool remote,
  final SessionBackend? relay,
  required final BrowserHistory history,
  required final ValueListenable<List<BridgeLocalServer>> servers,
  required final ValueChanged<String> onError,
  required final ValueChanged<String> onInfo,
  required final ValueChanged<Uri> onOpenInBrowser,
  required final ValueChanged<BrowserPickSubmitted> onAnnotate,
  final Future<String> Function(Uint8List png, Uri url) saveCapture =
      saveBrowserCapture,
  final ValueChanged<String>? onAttach,
  final ValueChanged<String>? onReveal,
  final VoidCallback? onFloat,
  final VoidCallback? onMoveToServer,
  final ValueChanged<String>? onAskAgain,
  final BrowserDefaults defaults = const BrowserDefaults(),
}) extends StatefulWidget {
  @override
  State<BrowserTab> createState() => _BrowserTabState();
}

class _BrowserTabState() extends State<BrowserTab> {
  final _address = TextEditingController();
  final _focus = FocusNode(debugLabel: 'browser address');
  final _findText = TextEditingController();
  final _findFocus = FocusNode(debugLabel: 'browser find');
  final _annotateFocus = FocusNode(debugLabel: 'browser annotate');
  final _bodyKey = GlobalKey();
  final _pageKey = GlobalKey();
  var _finding = false;
  StreamSubscription<BrowserShortcut>? _shortcuts;
  StreamSubscription<BrowserPickSubmitted>? _annotations;
  StreamSubscription<String>? _failures;

  BrowserStatus get _status => widget.page.status;

  @override
  void initState() {
    super.initState();
    widget.page.addListener(_pageChanged);
    _focus.addListener(_leftAddress);
    _listenPage();
    _showPageAddress();
    _resumeSoon(relayChanged: true);
  }

  @override
  void didUpdateWidget(BrowserTab old) {
    super.didUpdateWidget(old);
    final pageChanged = !identical(old.page, widget.page);
    if (pageChanged) _captured = null;
    final relayChanged = !identical(old.relay, widget.relay);
    if (pageChanged) {
      old.page.removeListener(_pageChanged);
      widget.page.addListener(_pageChanged);
      _endPickLater(old.page);
      _listenPage();
      if (!_focus.hasFocus) _showPageAddress();
      if (_finding) {
        _finding = false;
        unawaited(old.page.closeFind());
      }
    }
    if (relayChanged) _closeRelay();
    if (pageChanged || relayChanged) _resumeSoon(relayChanged: relayChanged);
  }

  @override
  void dispose() {
    widget.page.removeListener(_pageChanged);
    unawaited(_shortcuts?.cancel());
    unawaited(_annotations?.cancel());
    unawaited(_failures?.cancel());
    _endPickLater(widget.page);
    if (_finding) unawaited(widget.page.closeFind());
    _closeRelay();
    _address.dispose();
    _focus.dispose();
    _findText.dispose();
    _findFocus.dispose();
    _annotateFocus.dispose();
    super.dispose();
  }

  SessionBackend? _relayed;

  void _closeRelay() {
    final relay = _relayed;
    _relayed = null;
    if (relay != null) _closeOn(relay);
  }

  Future<void> _openRelay(
    SessionBackend relay,
    Uri address, {
    required bool person,
    bool pastCache = false,
  }) async {
    final page = widget.page;
    final shown = page.unloadedUrl == null && page.status.url == address;
    final renews = pastCache && shown && page.status.failure == null;
    if (person && page.unloadedUrl == null && !shown) page.wish(address);
    try {
      await relay.previewOpen(address.port);
    } catch (error) {
      if (page.unloadedUrl != null) page.allowRelay(null);
      widget.onError('Could not open $address: $error');
      return;
    }
    if (!mounted ||
        !identical(page, widget.page) ||
        !identical(relay, widget.relay)) {
      _closeOn(relay);
      return;
    }
    if (!identical(_relayed, relay)) _closeRelay();
    _relayed = relay;
    await (renews ? page.hardReload() : page.load(address, person: person));
  }

  Uri? _handedOver;

  void _leftAddress() {
    if (!_focus.hasFocus) _showPageAddress();
  }

  void _pageChanged() {
    final unloaded = widget.page.unloadedUrl;
    if (unloaded != null && !identical(unloaded, _handedOver)) {
      _resume(relayChanged: false);
    }
    if (!_focus.hasFocus) _showPageAddress();
    final status = _status;
    final url = status.url;
    if (url != null &&
        !widget.page.incognito &&
        widget.defaults.profiles.has(widget.page.profile) &&
        status.wished == null &&
        !status.loading &&
        status.failure == null &&
        (url.isScheme('http') || url.isScheme('https'))) {
      widget.history.visit(
        url,
        status.title,
        .now(),
        profile: widget.page.profile,
      );
    }
    setState(() {});
  }

  void _showPageAddress() {
    writeText(
      _address,
      TextEditingValue(text: _status.address?.toString() ?? ''),
    );
  }

  bool _viaRelay(Uri address) => widget.remote && browserIsLoopback(address);

  bool _mayLoad(Uri address) =>
      !_viaRelay(address) || widget.page.mayRelay(address);

  void _resumeSoon({required bool relayChanged}) {
    final page = widget.page;
    scheduleMicrotask(() {
      if (mounted && identical(page, widget.page)) {
        _resume(relayChanged: relayChanged);
      }
    });
  }

  void _resume({required bool relayChanged}) {
    _handedOver = widget.page.unloadedUrl;
    final url = widget.page.target;
    if (url == null || !_mayLoad(url)) return;
    if (_viaRelay(url) && widget.relay == null) return;
    if (widget.page.unloadedUrl != null || (relayChanged && _viaRelay(url))) {
      _load(url, person: widget.page.opening);
    }
  }

  void _open(Uri address, {bool guessed = false}) {
    final relayed = _viaRelay(address);
    if (relayed && widget.relay == null) {
      widget.onError(_noSession);
      return;
    }
    widget.page.allowRelay(relayed ? address : null);
    _load(address, person: true, guessed: guessed);
  }

  void _load(Uri address, {required bool person, bool guessed = false}) {
    if (_viaRelay(address)) {
      if (widget.relay case final relay?) {
        unawaited(_openRelay(relay, address, person: person));
      }
    } else {
      unawaited(widget.page.load(address, person: person, guessed: guessed));
    }
  }

  ({String host, VoidCallback run})? _askAgain() {
    final url = _status.url;
    final forget = widget.onAskAgain;
    if (url == null || forget == null || !url.isScheme('http')) return null;
    final host = browserPlainHostOf(url);
    return widget.defaults.profiles.plainOf(widget.page.profile).contains(host)
        ? (host: host, run: () => forget(host))
        : null;
  }

  void _openFind() {
    if (widget.page.target == null) return;
    if (!_finding) {
      _findText.clear();
      setState(() => _finding = true);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focusFind();
      });
      return;
    }
    _focusFind();
  }

  void _focusFind() {
    _findFocus.requestFocus();
    _findText.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _findText.text.length,
    );
  }

  void _listenPage() {
    unawaited(_shortcuts?.cancel());
    _shortcuts = widget.page.shortcuts.listen(_press);
    unawaited(_annotations?.cancel());
    _annotations = widget.page.annotations.listen(
      (pick) => widget.onAnnotate(pick),
    );
    unawaited(_failures?.cancel());
    _failures = widget.page.failures.listen(
      (message) => widget.onError(message),
    );
  }

  void _toggleAnnotate() {
    final page = widget.page;
    if (page.picking) {
      unawaited(page.cancelPick());
      return;
    }
    final ws = context.ws;
    _annotateFocus.requestFocus();
    unawaited(page.startPick((accent: ws.accent, onAccent: ws.onAccent)));
  }

  void _press(BrowserShortcut shortcut) {
    switch (shortcut) {
      case .zoomIn:
        unawaited(widget.page.zoomIn());
      case .zoomOut:
        unawaited(widget.page.zoomOut());
      case .resetZoom:
        unawaited(widget.page.resetZoom());
      case .find:
        _openFind();
      case .reload:
        if (widget.page.target != null) _reload();
      case .address:
        _focusAddress();
    }
  }

  void _focusAddress() {
    _focus.requestFocus();
    _address.selection = TextSelection(
      baseOffset: 0,
      extentOffset: _address.text.length,
    );
  }

  void _hardReload() {
    final url = widget.page.target;
    if (url == null) return;
    if (_viaRelay(url)) {
      final relay = widget.relay;
      if (relay == null) return widget.onError(_noSession);
      widget.page.allowRelay(url);
      unawaited(_openRelay(relay, url, person: true, pastCache: true));
    } else if (_mustLoad) {
      _load(url, person: true, guessed: widget.page.guesses(url));
    } else {
      unawaited(widget.page.hardReload());
    }
  }

  String? _captured;
  var _capturing = false;

  Future<void> _capture(Uri url) async {
    if (_capturing) return;
    final page = widget.page;
    setState(() => _capturing = true);
    final png = await page.capture();
    String? path;
    if (png != null) {
      try {
        path = await widget.saveCapture(png, url);
      } on Object catch (error) {
        widget.onError('Could not save the screenshot: $error');
      }
    }
    if (!mounted) return;
    if (!identical(page, widget.page)) {
      setState(() => _capturing = false);
      return;
    }
    setState(() {
      _capturing = false;
      if (path != null) _captured = path;
    });
  }

  Future<void> _inspect() async {
    if (await widget.page.inspect() == false && mounted) {
      widget.onInfo(browserInspectHint);
    }
  }

  void _toggleDeviceToolbar() {
    final viewport = widget.page.viewport;
    final body = _bodyKey.currentContext?.size ?? const Size(1024, 768);
    widget.page.setViewport(
      viewport == null
          ? widget.defaults.viewport ??
                responsiveDeviceViewport(body, zoom: widget.page.zoom)
          : null,
    );
  }

  Widget _page(DeviceViewport? viewport) {
    final page = widget.page;
    final view = KeyedSubtree(
      key: _pageKey,
      child: BrowserPageView(
        page: page,
        layoutWidth: viewport == null ? null : page.layoutSize.width,
      ),
    );
    return viewport == null
        ? LayoutBuilder(
            builder: (context, box) {
              page.shownAt(box.biggest);
              return view;
            },
          )
        : DeviceViewportFrame(
            viewport: viewport,
            zoom: page.zoom,
            onChanged: page.setViewport,
            child: view,
          );
  }

  void _closeFind() {
    setState(() => _finding = false);
    unawaited(widget.page.closeFind());
    unawaited(widget.page.focus());
  }

  void _search(String query) => unawaited(widget.page.search(query));

  void _step(int by) => unawaited(widget.page.stepFind(forward: by > 0));

  bool get _mustLoad => _status.failure != null || _status.url == null;

  void _refresh() {
    final url = widget.page.target;
    if (url != null && (_viaRelay(url) || _mustLoad)) {
      _open(url, guessed: widget.page.guesses(url));
      return;
    }
    unawaited(widget.page.reload());
  }

  void _reload() {
    final url = widget.page.target;
    if (url != null && _mayLoad(url) && (_viaRelay(url) || _mustLoad)) {
      _load(url, person: true, guessed: widget.page.guesses(url));
    } else if (widget.page.unloadedUrl == null) {
      unawaited(widget.page.reload());
    }
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent || event.logicalKey != .escape) {
      return .ignored;
    }
    _showPageAddress();
    _focus.unfocus();
    unawaited(widget.page.focus());
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final url = widget.page.target;
    final shown = widget.page.dialog?.url ?? url;
    final loading = _status.loading;
    final found = widget.page.found;
    final viewport = widget.page.viewport;
    final failure = _status.failure;
    final profiles = widget.defaults.profiles;
    MenuRow onPage(
      ValueChanged<VoidCallback> choose,
      String label,
      VoidCallback run, {
      Key? key,
      String? detail,
    }) => MenuRow(
      key: key,
      label: label,
      detail: detail,
      disabledReason: openPageFirst,
      onTap: url == null ? null : () => choose(run),
    );
    return Actions(
      actions: {
        FocusBrowserAddressIntent: CallbackAction<FocusBrowserAddressIntent>(
          onInvoke: (_) => _focusAddress(),
        ),
      },
      child: CallbackShortcuts(
        bindings: {
          ...Fixed.browserZoomIn.bind([widget.page.zoomIn, widget.page.zoomIn]),
          ...Fixed.browserZoomOut.bind([widget.page.zoomOut]),
          ...Fixed.browserResetZoom.bind([widget.page.resetZoom]),
          ...Fixed.browserFind.bind([_openFind]),
          if (url != null) ...Fixed.browserReload.bind([_refresh]),
          if (widget.page.picking)
            const SingleActivator(.escape): () =>
                unawaited(widget.page.cancelPick()),
        },
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            Stack(
              children: [
                browserToolbar(
                  context,
                  prefix: 'browser',
                  loading: loading,
                  back: _status.canGoBack ? widget.page.back : null,
                  forward: _status.canGoForward ? widget.page.forward : null,
                  refresh: loading
                      ? widget.page.stop
                      : url == null
                      ? null
                      : _refresh,
                  address: _address,
                  focus: _focus,
                  note: _status.wished == null
                      ? browserNotSecure(_status.url)
                            ? 'Not secure'
                            : null
                      : loading
                      ? 'Opening'
                      : 'Not open',
                  onKeyEvent: _key,
                  onError: widget.onError,
                  navigate: (url, {required guessed}) {
                    guessed && browserIsNearby(url)
                        ? _open(url.replace(scheme: 'http'))
                        : _open(url, guessed: guessed);
                    unawaited(widget.page.focus());
                  },
                  search: widget.defaults.searchTemplate,
                  listenable: widget.page,
                  actions: [
                    if (widget.page.profile != profiles.start)
                      _ProfileBadge(profiles.nameOf(widget.page.profile)),
                    LiquidIconButton(
                      key: const Key('browser open'),
                      icon: LucideIcons.externalLink,
                      tooltip: 'Open in system browser',
                      disabledReason: openPageFirst,
                      onPressed: shown == null
                          ? null
                          : () => widget.onOpenInBrowser(shown),
                    ),
                    LiquidIconButton(
                      key: const Key('browser annotate'),
                      icon: LucideIcons.mousePointerClick,
                      on: widget.page.picking,
                      tooltip: widget.page.picking
                          ? 'Cancel annotation (Esc)'
                          : 'Annotate elements, regions, and drawings',
                      semanticsLabel: widget.page.picking
                          ? 'Cancel annotation'
                          : 'Annotate preview',
                      disabledReason: widget.page.separate
                          ? browserSeparateNote
                          : openPageFirst,
                      focusNode: _annotateFocus,
                      onPressed: url == null || widget.page.separate
                          ? null
                          : _toggleAnnotate,
                    ),
                    LiquidIconButton(
                      key: const Key('browser capture'),
                      icon: LucideIcons.camera,
                      tooltip: 'Capture screenshot',
                      disabledReason: openPageFirst,
                      onPressed: _status.url == null || _capturing
                          ? null
                          : () => unawaited(_capture(_status.url!)),
                    ),
                    if (widget.onFloat case final float?)
                      LiquidIconButton(
                        key: const Key('browser float'),
                        icon: LucideIcons.pictureInPicture2,
                        tooltip: 'Float preview over chat',
                        disabledReason: url == null
                            ? openPageFirst
                            : 'A page through the preview relay stays in '
                                  'the right panel.',
                        onPressed: url == null || _viaRelay(url) ? null : float,
                      ),
                  ],
                  entries: (choose) => [
                    onPage(
                      choose,
                      'Find on page',
                      _openFind,
                      key: const Key('browser find'),
                      detail: Fixed.browserFind.display,
                    ),
                    onPage(choose, 'Hard reload', _hardReload),
                    onPage(
                      choose,
                      'Open DevTools',
                      () => unawaited(_inspect()),
                    ),
                    if (widget.page.separate)
                      onPage(
                        choose,
                        'Close separate preview window',
                        () => unawaited(widget.page.closeSeparate()),
                      )
                    else
                      onPage(
                        choose,
                        'Open separate preview window',
                        () => unawaited(widget.page.openSeparate()),
                      ),
                    if (widget.onMoveToServer case final move?)
                      onPage(
                        choose,
                        openInServerBrowser,
                        move,
                        key: const Key('browser move to server'),
                      ),
                    ...browserDisplayMenu(
                      choose,
                      enabled: url != null,
                      showDevice: viewport != null,
                      toggleDevice: _toggleDeviceToolbar,
                      appearance: widget.page.appearance,
                      onAppearance: (choice) =>
                          unawaited(widget.page.setAppearance(choice)),
                      zoom: ZoomRow.page(
                        page: widget.page,
                        enabled: url != null,
                      ),
                      profile: profiles.nameOf(widget.page.profile),
                      askAgain: _askAgain(),
                      clearCookies: () => unawaited(widget.page.clearCookies()),
                      clearCache: () => unawaited(widget.page.clearCache()),
                    ),
                  ],
                ),
                if (loading)
                  const Positioned(
                    left: 0,
                    right: 0,
                    bottom: 0,
                    child: _LoadingLine(),
                  ),
              ],
            ),
            if (viewport != null)
              BrowserDeviceToolbar(
                key: ObjectKey(widget.page),
                viewport: viewport,
                onChanged: widget.page.setViewport,
              ),
            Expanded(
              child: Stack(
                key: _bodyKey,
                children: [
                  if (url == null)
                    BrowserEmpty(
                      history: widget.history,
                      profile: widget.page.profile,
                      servers: widget.servers,
                      onOpen: _open,
                    )
                  else
                    _page(viewport),
                  if (widget.page.unloadedUrl case final url?)
                    Positioned.fill(
                      child: _mayLoad(url)
                          ? ColoredBox(color: context.ws.card)
                          : BrowserWaiting(url: url, onOpen: () => _open(url)),
                    ),
                  if (url != null && failure != null && !loading)
                    Positioned.fill(
                      child: BrowserUnreachable(
                        url: url,
                        failure: failure,
                        onReload: _refresh,
                        move: switch (widget.onMoveToServer) {
                          final move? => (
                            label: openInServerBrowser,
                            hint: _moveHint,
                            run: move,
                          ),
                          null => null,
                        },
                      ),
                    ),
                  Positioned(
                    top: WsMetrics.space4,
                    right: WsMetrics.space4,
                    child: ZoomIndicator(
                      key: ObjectKey(widget.page),
                      zoom: widget.page.zoom,
                    ),
                  ),
                  if (widget.page.picking)
                    Positioned(
                      top: WsMetrics.space3,
                      left: 0,
                      right: 0,
                      child: Center(
                        child: BrowserAnnotationTools(
                          tool: widget.page.pickTool,
                          onTool: (tool) =>
                              unawaited(widget.page.setPickTool(tool)),
                        ),
                      ),
                    ),
                  if (browserTargetSummary(widget.page.pickTargets).isNotEmpty)
                    Positioned(
                      right: WsMetrics.space3,
                      bottom: WsMetrics.space3,
                      child: BrowserAnnotationBox(
                        elements: widget.page.pickedElements,
                        targets: widget.page.pickTargets,
                        capturing: widget.page.capturingPick,
                        style: widget.page.pickStyle,
                        onStyle: (property, value) => unawaited(
                          widget.page.setPickStyle(property, value),
                        ),
                        onAttach: (comment) => unawaited(
                          widget.page.submitPick(comment: comment, send: false),
                        ),
                        onSend: (comment) => unawaited(
                          widget.page.submitPick(comment: comment, send: true),
                        ),
                        onCancel: () => unawaited(widget.page.cancelPick()),
                      ),
                    ),
                  if (widget.page.offers.isNotEmpty)
                    Positioned(
                      left: WsMetrics.space2,
                      right: WsMetrics.space2,
                      top: WsMetrics.space2,
                      child: BrowserOffers(page: widget.page),
                    ),
                  if (_captured case final path?)
                    Positioned(
                      left: WsMetrics.space3,
                      bottom: WsMetrics.space3,
                      child: BrowserCaptureToast(
                        key: ValueKey(path),
                        path: path,
                        onAttach: widget.onAttach == null
                            ? null
                            : () {
                                widget.onAttach!(path);
                                setState(() => _captured = null);
                              },
                        onReveal: widget.onReveal == null
                            ? null
                            : () => widget.onReveal!(path),
                        onClose: () => setState(() => _captured = null),
                      ),
                    ),
                  if (_finding)
                    Positioned(
                      top: WsMetrics.space4,
                      right: WsMetrics.space4,
                      child: DocumentFind(
                        hint: 'Find in page',
                        closeTooltip: 'Close find',
                        controller: _findText,
                        focusNode: _findFocus,
                        matches: found?.matches ?? 0,
                        label: found == null
                            ? ''
                            : '${found.active}/${found.matches}',
                        onQuery: _search,
                        onStep: _step,
                        onClose: _closeFind,
                      ),
                    ),
                  if (widget.page.dialog != null)
                    Positioned.fill(
                      child: BrowserDialogCard(page: widget.page),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const _LoadingLine() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final still = MediaQuery.disableAnimationsOf(context);
    return TweenAnimationBuilder<double>(
      tween: Tween<double>(begin: still ? 0.9 : 0.04, end: 0.9),
      duration: still ? .zero : const Duration(milliseconds: 5300),
      curve: const Cubic(0.1, 0.5, 0.2, 1),
      builder: (context, value, _) => LinearProgressIndicator(
        key: const Key('browser progress'),
        value: value,
        minHeight: 2,
        color: context.ws.accent,
        backgroundColor: Colors.transparent,
      ),
    );
  }
}

const openInServerBrowser = "Open in the agent host's browser";

const browserSeparateNote = 'This page is open in a separate preview window.';

class const BrowserOffers({super.key, required final BrowserPage page})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    spacing: WsMetrics.space2,
    children: [
      for (final offer in page.offers)
        DownloadCard(
          key: ObjectKey(offer),
          text: 'The page wants to download ${offer.name}.',
          onSave: () => unawaited(page.save(offer)),
          onClose: () => page.drop(offer),
        ),
    ],
  );
}

class const BrowserPageView({
  super.key,
  required final BrowserPage page,
  final double? layoutWidth,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: page,
    builder: (context, _) => page.separate
        ? Center(
            child: Column(
              mainAxisSize: .min,
              children: [
                Text(
                  browserSeparateNote,
                  textAlign: .center,
                  style: TextStyle(color: context.ws.textMuted),
                ),
                const SizedBox(height: WsMetrics.space2),
                GhostButton(
                  label: 'Close separate preview window',
                  onPressed: () => unawaited(page.closeSeparate()),
                ),
              ],
            ),
          )
        : _LaidOutPage(page: page, width: layoutWidth),
  );
}

class const _LaidOutPage({
  required final BrowserPage page,
  required final double? width,
}) extends StatefulWidget {
  @override
  State<_LaidOutPage> createState() => _LaidOutPageState();
}

class _LaidOutPageState() extends State<_LaidOutPage> {
  @override
  void initState() {
    super.initState();
    widget.page.layOut(widget.width);
  }

  @override
  void didUpdateWidget(_LaidOutPage old) {
    super.didUpdateWidget(old);
    widget.page.layOut(widget.width);
  }

  @override
  Widget build(BuildContext context) => widget.page.view;
}

class const _ProfileBadge(final String name) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Tooltip(
      message: name,
      child: Container(
        key: const Key('browser profile'),
        constraints: const BoxConstraints(maxWidth: 112),
        padding: const .symmetric(horizontal: WsMetrics.space2),
        decoration: roundedBox(null, border: ws.borderStrong),
        child: Text(
          name,
          maxLines: 1,
          overflow: .ellipsis,
          style: smallStyle(ws.textMuted),
        ),
      ),
    );
  }
}
