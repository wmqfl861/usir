// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/features/common/common.dart';

void main() {
  test('a name stays as it is', () {
    for (final name in [
      'Pixel 9',
      '小满的手机',
      'Téléphone de Zoé',
      'הטלפון של דנה',
    ]) {
      expect(nameLine(name), name);
    }
  });

  test('emoji stay in one piece', () {
    // A family joined from three, and a heart with its colour.
    for (final name in ['👨‍👩‍👧 手机', '❤️', '🇳🇿']) {
      expect(nameLine(name), name);
    }
  });

  test('it cannot add a line of its own', () {
    expect(nameLine('Pixel 9\n已验证'), 'Pixel 9 已验证');
    expect(nameLine('Pixel 9\u2028\r\n\t 已验证'), 'Pixel 9 已验证');
    expect(nameLine('a\u0000b\u0085c'), 'a b c');
  });

  test('it cannot turn around the text next to it', () {
    expect(nameLine('\u202eenohP\u202c'), 'enohP');
    expect(nameLine('\u2067\u200fPhone\u2069\u061c'), 'Phone');
  });

  test('two names that differ in nothing to see are the same', () {
    expect(nameLine('Pi\u200bxel\u2060 9\ufeff'), 'Pixel 9');
    expect(nameLine('Pixel\u00ad 9\u{e0041}\u{e007f}'), 'Pixel 9');
  });

  test('without anything to read there is no name', () {
    for (final name in [null, '', ' \n', '\u200b\u202e', '\u3164\u2800']) {
      expect(nameLine(name), isNull);
    }
  });

  test('a long one is cut between characters', () {
    expect(nameLine('a' * 64), 'a' * 64);
    expect(nameLine('a' * 65), '${'a' * 63}…');
    expect(nameLine('👨‍👩‍👧' * 5, length: 3), '👨‍👩‍👧👨‍👩‍👧…');
  });
}
