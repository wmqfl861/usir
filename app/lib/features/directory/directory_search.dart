// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/directory.dart';
import '../../core_api/generated/api/error.dart';

/// A search in the directory, page by page: [start] begins one, and [more]
/// goes on with it.
class DirectorySearch extends ChangeNotifier {
  DirectorySearch(this._ask);

  /// Asks the directory for a page.
  final Future<DirectoryPage> Function(DirectoryQuery query) _ask;

  /// How many pages without a community to show it reads before it waits for
  /// the user. The account's server leaves out some, so pages can be empty
  /// while there are more, and each one counts towards how often the account
  /// may search.
  static const emptyPages = 5;

  DirectoryQuery? _query;
  String? _cursor;

  /// Counts the searches: answers to an older one are void.
  int _run = 0;

  /// What was found so far, in the order of the directory.
  List<DirectoryCard> get cards => _cards;
  List<DirectoryCard> _cards = const [];

  /// Whether it is asking.
  bool get loading => _loading;
  bool _loading = false;

  /// Why the last page did not come, if it did not; [more] tries again.
  UsirError? get error => _error;
  UsirError? _error;

  /// Whether there is nothing more to find.
  bool get finished => _finished;
  bool _finished = false;

  /// Whether it goes on only when the user says so: see [emptyPages].
  bool get paused => _paused;
  bool _paused = false;

  /// Looks for what [query] says; its cursor has no meaning here.
  Future<void> start(DirectoryQuery query) {
    _run++;
    _query = query;
    _cursor = null;
    _cards = const [];
    _loading = false;
    _finished = false;
    return more();
  }

  /// Gets the next page, or the same one again after an [error].
  Future<void> more() async {
    final query = _query;
    if (query == null || _loading || _finished) return;
    final run = _run;
    _loading = true;
    _error = null;
    _paused = false;
    notifyListeners();
    final known = {for (final card in _cards) card.communityId};
    final before = _cards.length;
    try {
      for (var pages = 0; pages < emptyPages; pages++) {
        final page = await _ask(
          DirectoryQuery(
            text: query.text,
            category: query.category,
            tag: query.tag,
            lang: query.lang,
            cursor: _cursor,
          ),
        );
        if (run != _run) return;
        // The order can change between two pages, and then a community may
        // come twice.
        _cards = [
          ..._cards,
          for (final card in page.items)
            if (known.add(card.communityId)) card,
        ];
        _cursor = page.nextCursor;
        _finished = page.nextCursor == null;
        if (_finished || _cards.length > before) break;
      }
      _paused = !_finished && _cards.length == before;
    } on UsirError catch (error) {
      if (run != _run) return;
      _error = error;
    }
    _loading = false;
    notifyListeners();
  }

  @override
  void dispose() {
    _run++;
    super.dispose();
  }
}
