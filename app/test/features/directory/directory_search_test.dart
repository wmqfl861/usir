// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/features/directory/directory_search.dart';

DirectoryCard _card(String id) => DirectoryCard(
  communityId: id,
  serverName: 'usir.test',
  name: id,
  category: 'outdoors',
  tags: const ['tag'],
  lang: 'en',
  joinMode: JoinMode.open,
  memberCount: 3,
  updatedAtMs: 0,
);

void main() {
  /// The answers that are still to come, the oldest first.
  late List<(DirectoryQuery, Completer<DirectoryPage>)> asked;
  late DirectorySearch search;

  setUp(() {
    asked = [];
    search = DirectorySearch((query) {
      final answer = Completer<DirectoryPage>();
      asked.add((query, answer));
      return answer.future;
    });
  });

  List<String> found() => [for (final card in search.cards) card.communityId];

  test('drops the answer to a search that is over', () async {
    final first = search.start(const DirectoryQuery(text: 'first'));
    final second = search.start(const DirectoryQuery(text: 'second'));
    asked[1].$2.complete(DirectoryPage(items: [_card('b')]));
    await second;
    asked[0].$2.complete(DirectoryPage(items: [_card('a')], nextCursor: '1'));
    await first;
    expect(found(), ['b']);
    expect(search.finished, isTrue);
    expect(search.loading, isFalse);
  });

  test('has a community once, though it comes twice', () async {
    final first = search.start(const DirectoryQuery(tag: 'tag'));
    asked[0].$2.complete(
      DirectoryPage(items: [_card('a'), _card('b')], nextCursor: '1'),
    );
    await first;
    final next = search.more();
    expect(asked[1].$1, const DirectoryQuery(tag: 'tag', cursor: '1'));
    asked[1].$2.complete(DirectoryPage(items: [_card('b'), _card('c')]));
    await next;
    expect(found(), ['a', 'b', 'c']);
  });

  test('says nothing once the page is closed', () async {
    var changes = 0;
    search.addListener(() => changes++);
    final first = search.start(const DirectoryQuery());
    expect(changes, 1);
    search.dispose();
    asked[0].$2.complete(DirectoryPage(items: [_card('a')]));
    await first;
    expect(changes, 1);
  });
}
