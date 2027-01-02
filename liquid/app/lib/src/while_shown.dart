import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'theme/seam_lights.dart';

mixin OnScreen<T extends StatefulWidget> on State<T> {
  static final _watching = <OnScreen<StatefulWidget>>{};
  static AppLifecycleListener? _window;

  static void _check(Duration _) {
    if (_watching.isEmpty) {
      _window?.dispose();
      _window = null;
      return;
    }
    final sights = Sights();
    for (final place in _watching) {
      final box = place.context.findRenderObject();
      place._show(
        WidgetsBinding.instance.framesEnabled &&
            switch (box) {
              RenderBox() => sights.shows(box, minimum: place.minimumVisible),
              RenderSliver() => box.geometry?.visible ?? false,
              _ => false,
            },
      );
    }
    WidgetsBinding.instance.addPostFrameCallback(_check);
  }

  double get minimumVisible => 1;
  bool? _shown;
  void showing(bool shown);

  void _show(bool value) {
    if (value != _shown) showing(_shown = value);
  }

  void watch(bool active) {
    if (active &&
        Visibility.of(context) &&
        TickerMode.valuesOf(context).enabled) {
      if (_watching.add(this) && _window == null) {
        _window = AppLifecycleListener(
          onHide: () {
            for (final place in _watching) {
              place._show(false);
            }
          },
        );
        WidgetsBinding.instance.addPostFrameCallback(_check);
      }
    } else if (_watching.remove(this)) {
      _show(false);
    }
  }

  @override
  void dispose() {
    watch(false);
    super.dispose();
  }
}

class const WhileShown({
  super.key,
  required final Listenable listenable,
  required final WidgetBuilder builder,
}) extends StatefulWidget {
  @override
  State<WhileShown> createState() => _WhileShownState();
}

class _WhileShownState() extends State<WhileShown> {
  Listenable? _heard;
  Widget? _last;
  late bool _shown;

  void _hear() {
    _heard?.removeListener(_changed);
    _heard = _shown ? widget.listenable : null;
    _heard?.addListener(_changed);
  }

  void _changed() => setState(() {});

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _shown = Visibility.of(context);
    _hear();
  }

  @override
  void didUpdateWidget(WhileShown old) {
    super.didUpdateWidget(old);
    if (widget.listenable != old.listenable) _hear();
  }

  @override
  void dispose() {
    _heard?.removeListener(_changed);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => switch (_last) {
    final last? when !_shown => last,
    _ => _last = widget.builder(context),
  };
}
