import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../while_shown.dart';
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

class _ModelOfferState() extends State<ModelOffer> with OnScreen<ModelOffer> {
  late final _offers = widget.state.localModel.offers;
  Timer? _watch;
  bool _seen = false;

  @override
  double get minimumVisible => double.infinity;

  @override
  void showing(bool shown) {
    _watch?.cancel();
    if (!shown || _seen) return;
    _watch = Timer(ModelOffer.seenAfter, () {
      _seen = true;
      watch(false);
      _offers.seen(widget.place);
    });
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _offers.claim(this, widget.place);
    });
  }

  @override
  void dispose() {
    scheduleMicrotask(() => _offers.release(this));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _offers,
    builder: (context, _) {
      final winner = _offers.shows(this, widget.place);
      watch(winner && !_seen && (ModalRoute.isCurrentOf(context) ?? true));
      if (!winner) {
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
              child: OneLine(widget.text, compactStyle(context.ws.textMuted)),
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
