// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/reports.dart';

/// The reports that the user handed in to the operators of servers, page by
/// page: [more] gets the first page, and then every next one.
class HandedInReports extends ChangeNotifier {
  HandedInReports(this._ask);

  /// Asks the account's server for the page at a cursor.
  final Future<HandedInPage?> Function(String? cursor) _ask;

  String? _cursor;
  bool _isGone = false;

  /// Those that are here so far, the newest first.
  List<HandedInReport> get items => _items;
  List<HandedInReport> _items = const [];

  /// Whether it is asking.
  bool get loading => _loading;
  bool _loading = false;

  /// Why the last page did not come, if it did not; [more] tries again.
  UsirError? get error => _error;
  UsirError? _error;

  /// Whether there are no more.
  bool get finished => _finished;
  bool _finished = false;

  /// Whether the server is too old to say anything about them.
  bool get tooOld => _tooOld;
  bool _tooOld = false;

  /// Gets the next page, or the same one again after an [error].
  Future<void> more() async {
    if (_loading || _finished) return;
    _loading = true;
    _error = null;
    notifyListeners();
    try {
      final page = await _ask(_cursor);
      if (_isGone) return;
      if (page == null) {
        _tooOld = true;
        _finished = true;
      } else {
        _items = [..._items, ...page.items];
        _cursor = page.nextCursor;
        // The server is asked again only while that brings something.
        _finished = page.nextCursor == null || page.items.isEmpty;
      }
    } on UsirError catch (error) {
      if (_isGone) return;
      _error = error;
    }
    _loading = false;
    notifyListeners();
  }

  @override
  void dispose() {
    _isGone = true;
    super.dispose();
  }
}
