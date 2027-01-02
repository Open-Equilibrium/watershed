import 'dart:async';

import 'package:flutter/widgets.dart';

import 'owns.dart';
import 'text.dart' show textAtEnd;

class SaveOnBlur({
  super.debugLabel,
  super.onKeyEvent,
  required final Finishing finishing,
  required final VoidCallback save,
}) extends FocusNode {
  this {
    addListener(() {
      if (hasFocus) {
        finishing._active = this;
      } else {
        _forget();
        save();
      }
    });
  }

  void _forget() {
    if (finishing._active == this) finishing._active = null;
  }

  @override
  void dispose() {
    _forget();
    super.dispose();
  }
}

class Finishing() {
  SaveOnBlur? _active;
  final _held = <Object, void Function(List<Object?>)>{};
  final _saves = <Future<void>>{};

  Future<void> get saved => Future.wait(_saves);

  @visibleForTesting
  int get length => _held.length;

  VoidCallback add(VoidCallback finish) => addFitting(() {
    finish();
    return true;
  });

  VoidCallback addFitting(
    bool Function() finish, {
    Iterable<Object?> Function()? values,
  }) {
    final place = Object();
    _held[place] = (failed) {
      if (!finish()) failed.addAll([place, ...?values?.call()]);
    };
    return () => _held.remove(place);
  }

  List<Object?> run() {
    final failed = <Object?>[];
    for (final finish in [..._held.values]) {
      finish(failed);
    }
    _active?.save();
    return failed;
  }
}

class const BlurEdit({
  super.key,
  required final Finishing? finishing,
  final bool autofocus = false,
  required final String value,
  final String? draft,
  final bool Function()? edited,
  required final Future<bool> Function(String) save,
  required final Widget Function(TextEditingController, FocusNode) builder,
}) extends StatefulWidget {
  @override
  State<BlurEdit> createState() => _BlurEditState();
}

class _BlurEditState() extends State<BlurEdit> with Owns {
  late final _finishing = widget.finishing ?? Finishing();
  late String _seen = widget.value;
  late String _saved = _seen;
  late final _text = own(TextEditingController(text: widget.draft ?? _saved));
  late final _focus = own(SaveOnBlur(finishing: _finishing, save: _save));
  String? _pending;
  late bool _refused = widget.draft != null;
  var _writes = 0;

  @override
  void initState() {
    super.initState();
    if (widget.autofocus) {
      _text.value = textAtEnd(_saved);
      _focus.requestFocus();
    }
  }

  @override
  void didUpdateWidget(BlurEdit old) {
    super.didUpdateWidget(old);
    if (_pending != null || widget.value == _seen) return;
    _seen = widget.value;
    if (_text.text == _saved) _text.text = _seen;
    _saved = _seen;
  }

  void _save() {
    final text = _text.text;
    final edited =
        widget.edited?.call() ?? (text != (_pending ?? _saved) || _refused);
    if (!edited) return;
    final write = ++_writes;
    _pending = text;
    _refused = false;
    final saving = Future.microtask(() => widget.save(text)).then((ok) {
      if (!mounted || write != _writes) return;
      _pending = null;
      _refused = !ok;
      if (ok) {
        _saved = text;
      } else {
        _seen = widget.value;
      }
    });
    _finishing._saves.add(saving);
    unawaited(saving.whenComplete(() => _finishing._saves.remove(saving)));
  }

  @override
  void dispose() {
    if (_finishing._active == _focus) _save();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => TapRegion(
    groupId: _focus,
    onTapOutside: (_) {
      if (_focus.hasFocus) _focus.unfocus();
    },
    child: widget.builder(_text, _focus),
  );
}
