import '../rust/api/session.dart';

/// The favorite models after [model] is starred, or unstarred when it already is.
List<BridgeModelFavorite> toggleModelFavorite(
  List<BridgeModelFavorite> before,
  BridgeModelFavorite model,
) {
  bool same(BridgeModelFavorite other) =>
      other.provider == model.provider && other.model == model.model;
  return before.any(same)
      ? [
          for (final kept in before)
            if (!same(kept)) kept,
        ]
      : [...before, model];
}
