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
  double? _jumped;
  bool _closed = false;
  List<BridgeHeading> headings = const [];
  int current = 0;

  void start() {
    final page = BridgeResource(kind: .outline, page: views.page);
    _followed = follow(views.state.workspace, page).skip(1).listen((_) {
      _pause?.cancel();
      _pause = Timer(readBackPause, () => unawaited(read()));
    }, onError: views.state.readFailed);
    unawaited(WidgetsBinding.instance.endOfFrame.then((_) => read()));
  }

  Future<void> _read() async {
    final PageViews(:state, :page) = views;
    if (_closed || !views.ready.value || state.unsaved.holds(page)) return;
    try {
      final found = (await state.read(query(.outline, page: page))).outline;
      if (_closed) return;
      final kept = headings.elementAtOrNull(current)?.paragraph;
      headings = found.length < 3 ? const [] : found;
      final at = headings.indexWhere((h) => h.paragraph == kept);
      if (at < 0) _jumped = null;
      current = math.max(0, at);
      notifyListeners();
    } on Object catch (error) {
      if (!_closed) state.readFailed(error);
    }
  }

  void toggle() => menu.currentState?.toggle();

  void jump(BridgeHeading heading) {
    _jumped = double.nan;
    _select(headings.indexOf(heading));
    final caret = Caret(heading.view, 0, heading: heading);
    views.seekTo(caret, window: heading.index);
  }

  void land(double offset) {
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
    unawaited(_followed?.cancel());
    super.dispose();
  }
}
