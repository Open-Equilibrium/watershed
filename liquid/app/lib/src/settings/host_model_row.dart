import 'dart:async';

import '../rust/api/session.dart';
import '../session/backend.dart';
import '../session/model_favorites.dart';
import 'host_settings_pane.dart';

abstract class HostModelRowState<W extends HostPane>()
    extends HostPaneState<W> {
  List<BridgeProvider>? providers;
  List<BridgeModelFavorite> favorites = const [];
  BridgeModelChoice? choice;
  String? problem;
  int _chosen = 0;
  int _reads = 0;

  String get what;

  Future<BridgeModelChoice?> load(HostBackend host);

  Future<void> store(HostBackend host, BridgeModelChoice? next);

  @override
  Future<void> read() async {
    final (reading, chosenBefore) = (++_reads, _chosen);
    try {
      final (listed, starred, chosen) = await (
        widget.host.providers(),
        widget.host.favorites(),
        load(widget.host),
      ).wait;
      if (!mounted || reading != _reads) return;
      setState(() {
        if (providers == null) problem = null;
        providers = listed;
        favorites = starred;
        if (chosenBefore == _chosen) choice = chosen;
      });
    } on Object catch (error) {
      if (mounted && providers == null) {
        setState(() => problem = 'Could not read the $what: $error');
      }
    }
  }

  Future<void> choose(BridgeModelChoice? next) async {
    final chosen = ++_chosen;
    setState(() {
      choice = next;
      problem = null;
    });
    try {
      await queue((host) => store(host, next));
    } on Object catch (error) {
      if (mounted && chosen == _chosen) {
        setState(() => problem = 'Could not save the $what: $error');
      }
    }
  }

  Future<void> star(BridgeModelFavorite model) async {
    final next = toggleModelFavorite(favorites, model);
    setState(() => favorites = next);
    try {
      await queue((host) => host.setFavorites(next));
    } on Object catch (error) {
      if (mounted) {
        setState(() => problem = 'Could not save the favorite models: $error');
      }
    }
  }
}
