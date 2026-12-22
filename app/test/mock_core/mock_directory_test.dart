// SPDX-License-Identifier: AGPL-3.0-only

// The mock of DirectoryApi behaves as core/usir-ffi/src/api/directory.rs
// documents: categories also from the server's copy, searches narrowed by
// every field set, pages until next_cursor is gone, also past short and
// empty pages, and searching too often.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

Matcher _throwsUsir(String code, ErrorKind kind) => throwsA(
  isA<UsirError>()
      .having((e) => e.code, 'code', code)
      .having((e) => e.kind, 'kind', kind),
);

DirectoryCard _card(
  String id,
  String name, {
  String category = 'reading',
  List<String> tags = const ['书'],
  String lang = 'zh-Hans',
  int members = 10,
  int updated = 0,
  String? description,
}) => DirectoryCard(
  communityId: id,
  serverName: 'usir.test',
  name: name,
  description: description,
  category: category,
  tags: tags,
  lang: lang,
  joinMode: JoinMode.open,
  memberCount: members,
  updatedAtMs: updated,
);

const _categories = [
  DirectoryCategory(
    key: 'reading',
    names: [
      CategoryName(lang: 'zh-Hans', name: '阅读'),
      CategoryName(lang: 'en', name: 'Reading'),
    ],
  ),
  DirectoryCategory(
    key: 'outdoors',
    names: [
      CategoryName(lang: 'zh-Hans', name: '户外'),
      CategoryName(lang: 'en', name: 'Outdoors'),
    ],
  ),
];

final _cards = [
  _card('books', '读书会', members: 30, description: '每周一本'),
  _card('poems', 'Poetry Club', tags: ['Poems', '诗'], lang: 'en', members: 50),
  _card('hikes', '周末登山', category: 'outdoors', tags: ['登山'], members: 80),
  _card(
    'mixed',
    '书和山',
    category: 'outdoors',
    tags: ['登山', '书'],
    lang: 'zh-Hant',
  ),
];

DirectoryQuery _query({
  String? text,
  String? category,
  String? tag,
  String? lang,
  String? cursor,
}) => DirectoryQuery(
  text: text,
  category: category,
  tag: tag,
  lang: lang,
  cursor: cursor,
);

List<String> _ids(DirectoryPage page) => [
  for (final card in page.items) card.communityId,
];

void main() {
  setUpAll(installThrowingCore);

  test('categories, also from the copy while the directory is away', () async {
    final api = MockDirectoryApi(categoryList: _categories);
    final categories = await api.categories();
    expect(categories.map((c) => c.key), ['reading', 'outdoors']);
    expect(categories.first.names.map((n) => n.lang), ['zh-Hans', 'en']);

    api.available = false;
    expect(await api.categories(), hasLength(2));
    final never = MockDirectoryApi(available: false);
    await expectLater(
      never.categories(),
      _throwsUsir('USIR_DIRECTORY_UNAVAILABLE', ErrorKind.unavailable),
    );
  });

  test('every field that is set narrows the search', () async {
    final api = MockDirectoryApi(cards: _cards);
    // Nothing set: every listed community, the larger first.
    expect(_ids(await api.search(query: _query())), [
      'hikes',
      'poems',
      'books',
      'mixed',
    ]);
    expect(_ids(await api.search(query: _query(category: 'outdoors'))), [
      'hikes',
      'mixed',
    ]);
    expect(
      _ids(
        await api.search(
          query: _query(category: 'outdoors', tag: '书'),
        ),
      ),
      ['mixed'],
    );
    // Tags match as a whole, whatever the case.
    expect(_ids(await api.search(query: _query(tag: 'poems'))), ['poems']);
    expect(_ids(await api.search(query: _query(tag: '登'))), isEmpty);
    // zh finds zh-Hans and zh-Hant.
    expect(_ids(await api.search(query: _query(lang: 'zh'))), [
      'hikes',
      'books',
      'mixed',
    ]);
    expect(_ids(await api.search(query: _query(lang: 'en'))), ['poems']);
    expect(api.queries, hasLength(7));
  });

  test('keywords match names, descriptions and tags; names first', () async {
    final api = MockDirectoryApi(
      cards: [..._cards, _card('big', '大社群', members: 999)],
    );
    // "书" is in the names of "读书会" and "书和山" and a tag of "大社群":
    // the name matches first, the larger of them before the smaller, and
    // the much larger tag match after them.
    expect(_ids(await api.search(query: _query(text: '书'))), [
      'books',
      'mixed',
      'big',
    ]);
    // "登山": the name of "周末登山", a tag of "书和山".
    expect(_ids(await api.search(query: _query(text: '登山'))), [
      'hikes',
      'mixed',
    ]);
    expect(_ids(await api.search(query: _query(text: '每周'))), ['books']);
    expect(_ids(await api.search(query: _query(text: 'POETRY'))), ['poems']);
    expect(_ids(await api.search(query: _query(text: '潜水'))), isEmpty);
  });

  test('pages until next_cursor is gone', () async {
    final api = MockDirectoryApi(
      cards: [
        for (var i = 0; i < 5; i++) _card('c$i', '社群$i', members: 100 - i),
      ],
      pageSize: 2,
    );
    final seen = <String>[];
    String? cursor;
    var pages = 0;
    do {
      final page = await api.search(query: _query(cursor: cursor));
      seen.addAll(_ids(page));
      cursor = page.nextCursor;
      pages++;
    } while (cursor != null);
    expect(pages, 3);
    expect(seen, ['c0', 'c1', 'c2', 'c3', 'c4']);
    expect(api.queries.last.cursor, isNotNull);
  });

  test('a page can be short or empty while next_cursor is set', () async {
    final api = MockDirectoryApi(
      cards: [
        for (var i = 0; i < 5; i++) _card('c$i', '社群$i', members: 100 - i),
      ],
      pageSize: 2,
      // This account's server leaves out the first page, and one card of
      // the second.
      leftOut: {'c0', 'c1', 'c3'},
    );
    final pages = <DirectoryPage>[];
    String? cursor;
    do {
      final page = await api.search(query: _query(cursor: cursor));
      pages.add(page);
      cursor = page.nextCursor;
    } while (cursor != null);
    expect(pages.map(_ids), [
      <String>[],
      ['c2'],
      ['c4'],
    ]);
    expect(pages.first.nextCursor, isNotNull);
  });

  test('searching too often fails until the server lets it', () async {
    final api = MockDirectoryApi(
      cards: _cards,
      searchError: MockDirectoryApi.rateLimited,
    );
    await expectLater(
      api.search(query: _query(text: '书')),
      throwsA(
        isA<UsirError>()
            .having((e) => e.code, 'code', 'M_LIMIT_EXCEEDED')
            .having((e) => e.kind, 'kind', ErrorKind.rateLimited)
            .having((e) => e.retryAfterMs, 'retryAfterMs', isNotNull),
      ),
    );
    expect(api.queries, isEmpty);
    api.searchError = null;
    expect(_ids(await api.search(query: _query(text: '书'))), [
      'books',
      'mixed',
    ]);
  });

  test(
    'invalid queries fail, and searches fail while the directory is away',
    () async {
      final api = MockDirectoryApi(cards: _cards);
      for (final query in [
        _query(text: '字' * 101),
        _query(tag: '字' * 33),
        _query(cursor: 'not-a-cursor'),
      ]) {
        await expectLater(
          api.search(query: query),
          _throwsUsir('USIR_CLIENT_INVALID_INPUT', ErrorKind.invalidInput),
        );
      }
      // At the limits it is fine.
      await api.search(
        query: _query(text: '字' * 100, tag: '字' * 32),
      );
      api.available = false;
      await expectLater(
        api.search(query: _query()),
        _throwsUsir('USIR_DIRECTORY_UNAVAILABLE', ErrorKind.unavailable),
      );
    },
  );
}
