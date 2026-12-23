// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/features/conversation/message_text.dart';

const _style = TextStyle(fontWeight: FontWeight.w600);

Mention _mention(int start, int end) =>
    Mention(start: start, end: end, target: const MentionTarget.me());

/// The pieces of [text], those of [mentions] in brackets.
String _pieces(String text, List<Mention> mentions) => [
  for (final span in mentionSpans(text, mentions, _style))
    span.style == null ? span.text : '[${span.text}]',
].join();

void main() {
  test('mentions stand out', () {
    expect(_pieces('你好', []), '你好');
    expect(
      _pieces('@Ada 你好 @Ben', [_mention(0, 4), _mention(8, 12)]),
      '[@Ada] 你好 [@Ben]',
    );
  });

  test('places that make no sense are left out', () {
    expect(
      _pieces('@Ada 你好', [
        _mention(0, 4),
        // Overlaps the one before.
        _mention(2, 6),
        _mention(5, 5),
        _mention(7, 6),
        _mention(6, 99),
      ]),
      '[@Ada] 你好',
    );
  });

  test('all of a message shows unless it is much too long', () {
    expect(beginningOf(''), isNull);
    expect(beginningOf('好' * 1800), isNull);
    expect(beginningOf('好\n' * 36), isNull);
  });

  test('a long message is cut between two characters', () {
    expect(beginningOf('好' * 1801), '好' * 1200);
    // Eleven units each.
    const family = '👨‍👩‍👧‍👦';
    expect(family.length, 11);
    expect(beginningOf(family * 200), family * 109);
    // One character without an end.
    expect(beginningOf('a${'\u0301' * 5000}'), hasLength(1200));
  });

  test('many short lines are cut at the end of one', () {
    final lines = [for (var line = 1; line <= 40; line++) '$line'];
    expect(beginningOf(lines.join('\n')), lines.take(24).join('\n'));
  });
}
