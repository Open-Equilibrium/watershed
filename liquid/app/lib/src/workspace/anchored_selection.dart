import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

class AnchoredSelection() extends StaticSelectionContainerDelegate {
  final _edges = <bool, Offset>{};

  Offset get _origin => MatrixUtils.transformPoint(getTransformTo(null), .zero);

  @override
  SelectionResult handleSelectParagraph(SelectParagraphSelectionEvent event) {
    final result = super.handleSelectParagraph(event);
    final at = currentSelectionEndIndex;
    if (at < 0 || at + 1 >= selectables.length) return result;
    final line = selectables[at];
    final next = selectables[at + 1];
    if (line.getSelection()?.endOffset == line.contentLength &&
        next.size.height == 0 &&
        next.contentLength == 1) {
      dispatchSelectionEventToChild(next, const SelectAllSelectionEvent());
      currentSelectionEndIndex++;
    }
    return result;
  }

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
