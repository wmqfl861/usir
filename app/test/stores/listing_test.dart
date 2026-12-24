// SPDX-License-Identifier: AGPL-3.0-only

/// The texts that are pasted into the consoles of the two stores
/// (docs/stores/): each fits into its field, and pages and buttons of the app
/// are called there what they are called in the app.
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// The text of one field, in one language of one store.
typedef _Text = ({String store, String language, String field, String text});

final _marked = RegExp(
  r'<!-- (\S+) (\S+) (\S+) -->\n```text\n(.*?)\n```',
  dotAll: true,
);

String _document(String name) =>
    File('../docs/stores/$name').readAsStringSync();

List<_Text> _texts(String name) => [
  for (final match in _marked.allMatches(_document(name)))
    (store: match[1]!, language: match[2]!, field: match[3]!, text: match[4]!),
];

/// Every text of the app in [language], as the ARB files have it.
Set<String> _inApp(String language) => {
  for (final entry in Directory('lib/features').listSync(recursive: true))
    if (entry is File && entry.path.endsWith('_$language.arb'))
      for (final MapEntry(:key, :value) in (json.decode(
        entry.readAsStringSync(),
      ) as Map<String, dynamic>).entries)
        if (!key.startsWith('@')) value as String,
};

void main() {
  int characters(String text) => text.runes.length;
  int bytes(String text) => utf8.encode(text).length;

  // What each field takes, and how the store counts. Sources: docs/stores/.
  final limits = {
    ('apple', 'name'): (30, characters),
    ('apple', 'subtitle'): (30, characters),
    ('apple', 'promotional'): (170, characters),
    ('apple', 'keywords'): (100, bytes),
    ('apple', 'description'): (4000, characters),
    ('google', 'name'): (30, characters),
    ('google', 'short'): (80, characters),
    ('google', 'description'): (4000, characters),
  };
  final languages = {
    'apple': ['zh-Hans', 'en-GB'],
    'google': ['zh-CN', 'en-GB'],
  };

  test('the page in each store has every text, and each fits', () {
    final listing = _texts('listing.md');
    for (final MapEntry(key: (store, field), value: (limit, count))
        in limits.entries) {
      for (final language in languages[store]!) {
        final found = listing.where(
          (one) =>
              (one.store, one.field, one.language) == (store, field, language),
        );
        expect(found, hasLength(1), reason: '$store $field $language');
        expect(
          count(found.single.text),
          inInclusiveRange(2, limit),
          reason: '$store $field $language',
        );
      }
    }
    expect(listing, hasLength(limits.length * 2));
  });

  test('the notes for the reviewers fit', () {
    final [apple, google] = _texts('review-notes.md');
    expect((apple.store, google.store), ('apple', 'google'));
    expect(bytes(apple.text), lessThanOrEqualTo(4000));
    expect(characters(google.text), lessThanOrEqualTo(500));
  });

  test('keywords are longer than two characters and do not repeat', () {
    for (final one in _texts('listing.md')) {
      if (one.field != 'keywords') continue;
      final words = one.text.split(',');
      expect(words.toSet(), hasLength(words.length));
      for (final word in words) {
        expect(word, word.trim(), reason: one.language);
        expect(characters(word), greaterThan(2), reason: word);
        expect(word, isNot(contains('U社')));
      }
    }
  });

  test('Apple gets nothing about other phones and stores', () {
    final others = RegExp(
      'android|安卓|google play|谷歌|huawei|华为',
      caseSensitive: false,
    );
    for (final one in [..._texts('listing.md'), ..._texts('review-notes.md')]) {
      if (one.store != 'apple') continue;
      expect(
        others.stringMatch(one.text),
        isNull,
        reason: '${one.language} ${one.field}',
      );
    }
  });

  test('what stands first promises no price and no rank', () {
    final wrong = RegExp(
      r'free|best|top|no\. ?1|#1|new|免费|最好|第一|最新|限时',
      caseSensitive: false,
    );
    for (final one in _texts('listing.md')) {
      if (!const {'name', 'subtitle', 'short'}.contains(one.field)) continue;
      expect(wrong.stringMatch(one.text), isNull, reason: one.text);
      // Letters, digits and punctuation, but no emoji.
      expect(one.text.runes.where((rune) => rune > 0xFFFF), isEmpty);
    }
  });

  group('the names of pages and buttons are those of the app', () {
    // Not from the app: types of Android's services.
    const others = {'datasync', 'remotemessaging'};

    test('in English', () {
      final names = {for (final text in _inApp('en')) text.toLowerCase()};
      final texts = [
        for (final name in ['review-notes.md', 'forms.md', 'listing.md'])
          for (final match in RegExp(
            r'```text\n(.*?)\n```',
            dotAll: true,
          ).allMatches(_document(name)))
            match[1]!,
      ];
      final quoted = {
        for (final text in texts)
          for (final match in RegExp('"([^"\n]+)"').allMatches(text))
            match[1]!.toLowerCase(),
      };
      expect(quoted, contains('continue with a key identity'));
      expect(quoted.difference(others).difference(names), isEmpty);
    });

    test('in Chinese', () {
      final names = _inApp('zh');
      final quoted = {
        for (final one in _texts('listing.md'))
          for (final match in RegExp('“([^”\n]+)”').allMatches(one.text))
            match[1]!,
      };
      expect(quoted, contains('App 自己保持连接'));
      expect(quoted.difference(names), isEmpty);
    });
  });
}
