import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import '../../menu.dart';
import '../../rust/api/workspace.dart';
import '../follow.dart';
import '../page_views.dart';
import '../reread.dart';
import '../section_block.dart';
import '../workspace_state.dart';

extension HeadingTitle on BridgeHeading {
  String get title => text.isEmpty ? 'Untitled' : text;
}

class PageOutline(final PageViews views) extends ChangeNotifier {
  final menu = GlobalKey<MenuButtonState<BridgeHeading>>();
  late final read = Reread(_read);
  StreamSubscription<BridgeChange>? _followed;
  Timer? _pause;
  Timer? _limit;
  bool _stale = true;
  bool _scheduled = false;
  bool? _wide;
  double? _jumped;
  bool _closed = false;
  List<BridgeHeading>? _found;
  List<BridgeHeading> get headings =>
      (_found?.length ?? 0) < 3 ? const [] : _found!;
  int current = 0;

  void start() {
    final page = BridgeResource(kind: .outline, page: views.page);
    _followed = follow(views.state.workspace, page).skip(1).listen((_) {
      _stale = true;
      if (_wide != true) return;
      _pause?.cancel();
      _pause = Timer(readBackPause, refresh);
      _limit ??= Timer(const Duration(seconds: 1), refresh);
    }, onError: views.state.readFailed);
  }

  set wide(bool? value) {
    if (_wide == value) return;
    _wide = value;
    discover();
  }

  void discover() {
    if (_wide != true || !_stale || _scheduled || _limit != null) return;
    _scheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      if (_limit == null) refresh();
    });
  }

  bool get _enough {
    if (headings.isNotEmpty) return true;
    final placed = views.placedViews;
    if (_found == null && (views.count ?? 0) > placed.length) return true;
    var count = _found?.where((h) => !placed.contains(h.view)).length ?? 0;
    for (final id in placed) {
      if (views.keyFor(id).currentState case final SectionBlockState section) {
        for (final p in section.model.paras) {
          if (p.style case .heading1 || .heading2 || .heading3) count++;
          if (count >= 3) return true;
        }
      }
    }
    return false;
  }

  void refresh() {
    _pause?.cancel();
    _limit?.cancel();
    _limit = null;
    if (!_closed && _stale && _wide == true && _enough) unawaited(read());
  }

  Future<void> _read() async {
    final PageViews(:state, :page) = views;
    if (_closed ||
        !_stale ||
        _wide == null ||
        !views.ready.value ||
        state.unsaved.holds(page)) {
      return;
    }
    _stale = false;
    try {
      final found = (await state.read(query(.outline, page: page))).outline;
      if (_closed) return;
      final kept = headings.elementAtOrNull(current)?.paragraph;
      _found = found;
      final at = headings.indexWhere((h) => h.paragraph == kept);
      if (at < 0) _jumped = null;
      current = math.max(0, at);
      notifyListeners();
    } on Object catch (error) {
      _stale = true;
      if (!_closed) state.readFailed(error);
    }
  }

  Future<void> toggle() async {
    await read();
    if (!_closed && headings.isNotEmpty && menu.currentState == null) {
      await WidgetsBinding.instance.endOfFrame;
    }
    menu.currentState?.toggle();
  }

  void jump(BridgeHeading heading) {
    final caret = Caret(heading.view, 0, heading: heading);
    views.seekTo(caret, window: heading.index);
  }

  void seeking(BridgeHeading? heading) {
    _jumped = heading == null ? null : double.nan;
    if (heading != null) _select(headings.indexOf(heading));
  }

  void land(double? offset) {
    if (_jumped != null) _jumped = offset;
  }

  void readAt(double offset, Offset point) {
    if (_jumped case final at? when at.isNaN || at == offset) return;
    _jumped = null;
    if (offset <= 0) return _select(0);
    final id = views.blockAt(point);
    final index = id == null ? null : views.indexOf(id);
    if (index == null) return;
    final block = views.keyFor(id!).currentState;
    final editor = block is SectionBlockState ? block.editor : null;
    final line = editor?.lineAt(point) ?? 0;
    bool read(BridgeHeading h) =>
        h.index < index || h.view == id && h.line <= line;
    _select(headings.lastIndexWhere(read));
  }

  void _select(int at) {
    final before = current;
    current = math.max(0, at);
    if (current != before) notifyListeners();
  }

  @override
  void dispose() {
    _closed = true;
    _pause?.cancel();
    _limit?.cancel();
    unawaited(_followed?.cancel());
    super.dispose();
  }
}
