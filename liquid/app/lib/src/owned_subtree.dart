import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'listening.dart';

class OwnedSubtree<T extends Object> extends StatelessWidget {
  const OwnedSubtree({super.key, required this.owner, required this.builder});

  final ValueListenable<T> owner;
  final Widget Function(T owner) builder;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: owner,
    builder: (context, shown, _) => _Owned(
      key: ObjectKey(shown),
      shown: shown,
      owner: owner,
      child: builder(shown),
    ),
  );
}

Future<R?> showOwnedDialog<R>({
  required BuildContext context,
  required WidgetBuilder builder,
  Color? barrierColor,
}) {
  final result = showDialog<R>(
    context: context,
    barrierColor: barrierColor,
    builder: builder,
  );
  ownTopRoute(context);
  return result;
}

void ownTopRoute(BuildContext context) {
  final owned = context.findAncestorStateOfType<_OwnedState>();
  if (owned == null) return;
  Navigator.of(context, rootNavigator: true).popUntil((route) {
    if (owned._routes.add(route)) {
      route.popped.whenComplete(() => owned._routes.remove(route)).ignore();
    }
    return true;
  });
}

class _Owned extends StatefulWidget {
  const _Owned({
    super.key,
    required this.shown,
    required this.owner,
    required this.child,
  });

  final Object shown;
  final ValueListenable<Object> owner;
  final Widget child;

  @override
  State<_Owned> createState() => _OwnedState();
}

class _OwnedState extends State<_Owned> with Listening {
  final _focus = FocusNode(canRequestFocus: false, skipTraversal: true);
  final _pointers = <int>{};
  final _routes = <Route<Object?>>{};
  var _left = false;

  @override
  void initState() {
    super.initState();
    listen(widget.owner, _leave);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_track);
  }

  @override
  void dispose() {
    FocusManager.instance.removeEarlyKeyEventHandler(_swallow);
    _focus.dispose();
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_track);
    super.dispose();
  }

  void _track(PointerEvent event) {
    if (event is PointerDownEvent) {
      _pointers.add(event.pointer);
    } else if (event is PointerUpEvent || event is PointerCancelEvent) {
      _pointers.remove(event.pointer);
    }
  }

  KeyEventResult _swallow(KeyEvent _) =>
      _focus.hasFocus ? KeyEventResult.handled : KeyEventResult.ignored;

  void _leave() {
    if (_left) return;
    _left = true;
    FocusManager.instance.addEarlyKeyEventHandler(_swallow);
    _pointers.forEach(GestureBinding.instance.cancelPointer);
    for (final route in [..._routes]) {
      if (route.isActive) route.navigator?.removeRoute(route);
    }
  }

  @override
  Widget build(BuildContext context) =>
      Focus(focusNode: _focus, child: widget.child);
}
