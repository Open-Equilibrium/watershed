import 'package:flutter/widgets.dart';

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
