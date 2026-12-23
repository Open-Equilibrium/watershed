class MovedRowsNotice() {
  Future<void> Function(Map<String, Object?> json)? saveTo;

  var _noticed = false;

  bool get noticed => _noticed;

  void restore(Map<String, Object?>? json) =>
      _noticed = json?['noticed'] == true;

  Future<void> markNoticed() async {
    _noticed = true;
    await saveTo?.call({'noticed': true});
  }
}

final movedRowsNotice = MovedRowsNotice();
