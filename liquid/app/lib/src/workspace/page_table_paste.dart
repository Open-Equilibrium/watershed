import 'dart:async';

import '../format.dart';
import '../rust/api/cells.dart';
import 'block_insert.dart';
import 'page_views.dart';
import 'workspace_state.dart';

Future<void> pasteTable(
  BlockInsertion place,
  BridgeTableCells cells,
  BridgeRegion region, {
  required String? text,
}) async {
  final views = place.views;
  final state = views.state;
  final BridgeMadeTable made;
  try {
    made = await state.inTurn(
      'Pasting…',
      (write) => write(
        (workspace) => workspace.pasteTable(
          page: views.page,
          after: place.after,
          replace: place.replace?.call(),
          name: '',
          cells: cells,
          region: region,
        ),
        (made) => made.applied,
      ),
    );
  } on Object catch (error) {
    return state.report('Liquid did not make a Table: $error');
  }
  state.inform(
    'Made a Table from ${counted(made.rows, 'row')}',
    undo: state.undoFor(made.applied),
    open: text == null || text.isEmpty
        ? null
        : () => unawaited(_keepText(views, made, text)),
    openLabel: 'Keep as text',
  );
}

Future<void> _keepText(PageViews views, BridgeMadeTable made, String text) =>
    views
        .write(
          mutation(
            .addSection,
            page: views.page,
            after: made.applied.view,
            text: text.replaceAll('\r\n', '\n').trimRight(),
          ),
          const [],
        )
        .then(
          (_) => views.write(
            mutation(.deleteTable, block: made.applied.block),
            const [],
          ),
        )
        .then((_) {}, onError: (Object _) {});
