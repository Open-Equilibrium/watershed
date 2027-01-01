import 'package:flutter/material.dart';

class AnchoredSelection() extends StaticSelectionContainerDelegate {
  final _edges = <bool, Offset>{};

  Offset get _origin => MatrixUtils.transformPoint(getTransformTo(null), .zero);

  @override
  void updateLastSelectionEdgeLocation({
    required Offset globalSelectionEdgeLocation,
    required bool forEnd,
  }) {
    _edges[forEnd] = globalSelectionEdgeLocation - _origin;
    super.updateLastSelectionEdgeLocation(
      globalSelectionEdgeLocation: globalSelectionEdgeLocation,
      forEnd: forEnd,
    );
  }

  @override
  void clearInternalSelectionState() {
    _edges.clear();
    super.clearInternalSelectionState();
  }

  @override
  void didChangeSelectables() {
    for (final MapEntry(key: forEnd, value: edge) in _edges.entries) {
      super.updateLastSelectionEdgeLocation(
        globalSelectionEdgeLocation: _origin + edge,
        forEnd: forEnd,
      );
    }
    super.didChangeSelectables();
  }
}
