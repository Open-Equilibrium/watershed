import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'local_model.dart';
import 'workspace_state.dart';

class const ModelOffer({
  super.key,
  required final WorkspaceState state,
  required final OfferPlace place,
  required final String text,
  required final String action,
  required final VoidCallback onAction,
  final Widget Function(Widget offer)? around,
  final Widget? otherwise,
}) extends StatefulWidget {
  static const seenAfter = Duration(seconds: 2);

  @override
  State<ModelOffer> createState() => _ModelOfferState();
}

class _ModelOfferState extends State<ModelOffer> {
  static const _look = Duration(milliseconds: 500);

  late final _offers = widget.state.localModel.offers;
  Timer? _watch;
  var _inView = Duration.zero;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _offers.claim(this, widget.place);
    });
    _watch = Timer.periodic(_look, _looked);
  }

  @override
  void dispose() {
    _watch?.cancel();
    scheduleMicrotask(() => _offers.release(this));
    super.dispose();
  }

  bool get _visible {
    final focused = WidgetsBinding.instance.lifecycleState;
    if (!_offers.shows(this, widget.place) ||
        focused != null && focused != .resumed ||
        !(ModalRoute.of(context)?.isCurrent ?? true) ||
        !TickerMode.valuesOf(context).enabled) {
      return false;
    }
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.hasSize || box.size.isEmpty) return false;
    final window = Offset.zero & MediaQuery.sizeOf(context);
    final at = box.localToGlobal(Offset.zero) & box.size;
    final scroll = Scrollable.maybeOf(context)?.context.findRenderObject();
    final view = scroll is RenderBox && scroll.hasSize
        ? window.intersect(scroll.localToGlobal(Offset.zero) & scroll.size)
        : window;
    return view.contains(at.topLeft) && view.contains(at.bottomLeft);
  }

  void _looked(Timer _) {
    _inView = _visible ? _inView + _look : Duration.zero;
    if (_inView < ModelOffer.seenAfter) return;
    _watch?.cancel();
    _offers.seen(widget.place);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _offers,
    builder: (context, _) {
      if (!_offers.shows(this, widget.place)) {
        return widget.otherwise ?? const SizedBox.shrink();
      }
      final offer = Row(
        key: Key('offer ${widget.place.name}'),
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          Flexible(
            child: Tooltip(
              message: widget.text,
              excludeFromSemantics: true,
              child: Text(
                widget.text,
                maxLines: 1,
                overflow: .ellipsis,
                style: compactStyle(context.ws.textMuted),
              ),
            ),
          ),
          SecondaryButton(
            label: widget.action,
            onPressed: () {
              _offers.clicked(widget.place);
              widget.onAction();
            },
          ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Don’t show this here',
            onPressed: () => _offers.hide(widget.place),
          ),
        ],
      );
      return widget.around?.call(offer) ?? offer;
    },
  );
}
