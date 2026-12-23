import 'package:liquid/src/rust/api/history.dart';

const you = BridgeActor(kind: .person, id: 'benni');

BridgeEntry entry(
  String id,
  String title, {
  String? page,
  bool revertable = true,
  bool undone = false,
  bool purged = false,
  String? deletedTable,
  String? deletedPage,
  String? deletedSource,
  BridgeActor actor = you,
  BridgeActor? approver,
  bool toReview = false,
  bool quiet = false,
  BridgeActor? keptBy,
}) => BridgeEntry(
  actions: [id],
  cursor: id,
  at: DateTime.now().millisecondsSinceEpoch,
  actor: actor,
  approver: approver,
  origin: .app,
  allowedBy: 'Can manage',
  title: title,
  page: page,
  undone: undone,
  revertable: revertable,
  purged: purged,
  deletedTable: deletedTable,
  deletedPage: deletedPage,
  deletedSource: deletedSource,
  toReview: toReview,
  quiet: quiet,
  keptBy: keptBy,
);
