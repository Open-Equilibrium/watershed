import 'package:flutter/foundation.dart';

import 'session_state.dart';

typedef ThreadRef = ({String? address, String id});

ThreadRef refOf(HostThread listed) =>
    (address: listed.address, id: listed.thread.id);

class ThreadSelection extends ChangeNotifier {
  final _refs = <ThreadRef>{};
  ThreadRef? _anchor;

  List<HostThread> order = const [];
  HostThread? open;

  bool holds(HostThread listed) => _refs.contains(refOf(listed));

  List<HostThread> get threads => [
    for (final listed in order)
      if (holds(listed)) listed,
  ];

  void toggle(HostThread listed) {
    final ref = refOf(listed);
    final open = this.open;
    if (_refs.isEmpty && open != null && refOf(open) != ref) {
      _refs.addAll([refOf(open), ref]);
    } else if (!_refs.remove(ref)) {
      _refs.add(ref);
    }
    if (_refs.contains(ref)) {
      _anchor = ref;
    } else if (_anchor == ref) {
      _anchor = null;
    }
    notifyListeners();
  }

  void extendTo(HostThread listed) {
    final refs = [for (final shown in order) refOf(shown)];
    final open = this.open;
    final anchor = _refs.isEmpty && open != null ? refOf(open) : _anchor;
    final from = anchor == null ? -1 : refs.indexOf(anchor);
    final to = refs.indexOf(refOf(listed));
    if (from < 0 || to < 0) {
      _refs.add(refOf(listed));
      _anchor = refOf(listed);
    } else {
      _refs.addAll(
        from <= to ? refs.sublist(from, to + 1) : refs.sublist(to, from + 1),
      );
      _anchor = anchor;
    }
    notifyListeners();
  }

  void keep(Iterable<HostThread> kept) {
    _refs
      ..clear()
      ..addAll(kept.map(refOf));
    if (!_refs.contains(_anchor)) _anchor = null;
    notifyListeners();
  }

  void clear() {
    if (_refs.isEmpty && _anchor == null) return;
    keep(const []);
  }
}
