// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/directory.dart';
import '../generated/api/error.dart';
import 'mock_support.dart';

/// The mock of [DirectoryApi], on fake data in memory. WP6 adds a fake here
/// for every function it gives the Rust object.
///
/// The directory has [categoryList] and the listed communities' [cards].
/// The mock matches keywords as case-insensitive substrings of a card's
/// name, description and tags; the real directory also matches Chinese by
/// adjacent characters and other words by prefixes.
class MockDirectoryApi with MockOpaque implements DirectoryApi {
  MockDirectoryApi({
    this.categoryList = const [],
    this.cards = const [],
    this.pageSize = 20,
    this.available = true,
  });

  /// The error while the directory cannot be reached.
  static const unavailable = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_DIRECTORY_UNAVAILABLE',
    message: 'the directory cannot be reached (mock core)',
  );

  static const _cursorPrefix = 'mock-cursor-';

  /// The interest categories.
  List<DirectoryCategory> categoryList;

  /// The listed communities.
  List<DirectoryCard> cards;

  /// Cards per page.
  int pageSize;

  /// Whether the directory can be reached. While it cannot, searches fail
  /// and the categories come from the server's copy, unless it never got
  /// one ([categoryList] empty).
  bool available;

  /// The queries the mock took so far.
  final List<DirectoryQuery> queries = [];

  @override
  Future<List<DirectoryCategory>> categories() async {
    if (!available && categoryList.isEmpty) throw unavailable;
    return categoryList;
  }

  @override
  Future<DirectoryPage> search({required DirectoryQuery query}) async {
    final text = query.text?.toLowerCase();
    final tag = query.tag?.toLowerCase();
    final lang = query.lang?.toLowerCase();
    if ((text != null && text.runes.length > 100) ||
        (tag != null && tag.runes.length > 32)) {
      throw MockErrors.invalidInput;
    }
    var start = 0;
    final cursor = query.cursor;
    if (cursor != null) {
      final offset = cursor.startsWith(_cursorPrefix)
          ? int.tryParse(cursor.substring(_cursorPrefix.length))
          : null;
      if (offset == null || offset < 0) throw MockErrors.invalidInput;
      start = offset;
    }
    if (!available) throw unavailable;
    queries.add(query);

    bool named(DirectoryCard card) =>
        text != null && card.name.toLowerCase().contains(text);
    bool matches(DirectoryCard card) =>
        (query.category == null || card.category == query.category) &&
        (tag == null || card.tags.any((t) => t.toLowerCase() == tag)) &&
        // zh finds zh-Hans and zh-Hant.
        (lang == null ||
            card.lang.toLowerCase() == lang ||
            card.lang.toLowerCase().startsWith('$lang-')) &&
        (text == null ||
            named(card) ||
            (card.description?.toLowerCase().contains(text) ?? false) ||
            card.tags.any((t) => t.toLowerCase().contains(text)));

    // Name matches first, then larger communities, then recent changes.
    final found = cards.where(matches).toList()
      ..sort((a, b) {
        final byName = (named(a) ? 0 : 1).compareTo(named(b) ? 0 : 1);
        if (byName != 0) return byName;
        final bySize = b.memberCount.compareTo(a.memberCount);
        return bySize != 0 ? bySize : b.updatedAtMs.compareTo(a.updatedAtMs);
      });
    final from = start < found.length ? start : found.length;
    final end = start + pageSize < found.length
        ? start + pageSize
        : found.length;
    return DirectoryPage(
      items: found.sublist(from, end),
      nextCursor: end < found.length ? '$_cursorPrefix$end' : null,
    );
  }
}
