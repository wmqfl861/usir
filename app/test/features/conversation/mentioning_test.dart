// SPDX-License-Identifier: AGPL-3.0-only

// The text that the user writes: what becomes of its mentions while they go
// on writing.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/features/conversation/mentioning.dart';

Mentioned _member(String id, String name) =>
    (target: MentionTarget.member(memberId: id), name: name);

final _ada = _member('ada', 'Ada');
final _ben = _member('ben', '小本');

const Mentioned _everyone = (target: MentionTarget.everyone(), name: '所有人');

/// Puts the cursor at [offset].
void _tap(MentioningController text, int offset) =>
    text.selection = TextSelection.collapsed(offset: offset);

/// Writes [added] where the cursor is, in place of what is selected or of
/// the last [instead] characters, as a keyboard does.
void _type(MentioningController text, String added, {int instead = 0}) {
  final value = text.value;
  final from = value.selection.start - instead;
  text.value = TextEditingValue(
    text: value.text.replaceRange(from, value.selection.end, added),
    selection: TextSelection.collapsed(offset: from + added.length),
  );
}

void _delete(MentioningController text) =>
    _type(text, '', instead: text.selection.isCollapsed ? 1 : 0);

/// What [text] calls those whom it mentions, and who they are.
List<(String, MentionTarget)> _mentioned(MentioningController text) => [
  for (final Mention(:start, :end, :target) in text.mentions)
    (text.text.substring(start, end), target),
];

final _isAda = ('@Ada', _ada.target);
final _isBen = ('@小本', _ben.target);
final _isEveryone = ('@所有人', _everyone.target);

void main() {
  late MentioningController text;

  setUp(() {
    text = MentioningController();
    addTearDown(text.dispose);
    _tap(text, 0);
  });

  group('An @', () {
    test('asks for a name', () {
      for (final before in ['', '你好', 'see ', '(', '\n']) {
        text.clear();
        _type(text, before);
        expect(text.asks, isFalse, reason: before);
        _type(text, '@');
        expect(text.asks, isTrue, reason: before);
      }
    });

    test('can be a wide one', () {
      _type(text, '＠');
      expect(text.asks, isTrue);
      text.mention(_ada);
      expect(text.text, '@Ada ');
    });

    test('can come with the word before it', () {
      _type(text, 'nihao');
      _type(text, '你好@', instead: 5);
      expect(text.asks, isTrue);
    });

    test('in a mail address asks for nothing', () {
      _type(text, 'ada');
      _type(text, '@');
      expect(text.asks, isFalse);
      text.mention(_ben);
      expect(text.text, 'ada@@小本 ');
      expect(_mentioned(text), [_isBen]);
    });

    test('asks only once', () {
      _type(text, '@');
      _type(text, 'a');
      expect(text.asks, isFalse);
      _delete(text);
      expect(text.text, '@');
      expect(text.asks, isFalse);
    });

    test('gives way to the name', () {
      _type(text, '你好 @');
      text.mention(_ada);
      expect(text.text, '你好 @Ada ');
      expect(text.selection, const TextSelection.collapsed(offset: 8));
      expect(_mentioned(text), [_isAda]);
      expect(text.asks, isFalse);
    });

    test('is not needed for a name', () {
      _type(text, '你好！');
      _tap(text, 2);
      text.mention(_ada);
      expect(text.text, '你好@Ada ！');
      expect(text.selection, const TextSelection.collapsed(offset: 7));
      expect(_mentioned(text), [_isAda]);
    });
  });

  test('A name takes the place of what is selected', () {
    _type(text, 'hello there');
    text.selection = const TextSelection(baseOffset: 6, extentOffset: 11);
    text.mention(_ada);
    expect(text.text, 'hello @Ada ');
    expect(_mentioned(text), [_isAda]);
  });

  test('A field that was never touched takes a name at its end', () {
    final fresh = MentioningController()..text = '你好 ';
    addTearDown(fresh.dispose);
    expect(fresh.selection.isValid, isFalse);
    fresh.mention(_ada);
    expect(fresh.text, '你好 @Ada ');
    expect(_mentioned(fresh), [_isAda]);
  });

  group('A mention', () {
    setUp(() {
      _type(text, '你好 ');
      text.mention(_ada);
      _type(text, '早');
      expect(text.text, '你好 @Ada 早');
    });

    test('moves with the text before it', () {
      _tap(text, 0);
      _type(text, '大家');
      expect(_mentioned(text), [_isAda]);
      _delete(text);
      _delete(text);
      _tap(text, 3);
      _delete(text);
      expect(text.text, '你好@Ada 早');
      expect(_mentioned(text), [_isAda]);
    });

    test('stays where it is while the text after it changes', () {
      _type(text, '上好');
      _tap(text, 7);
      _type(text, '，');
      expect(text.text, '你好 @Ada， 早上好');
      expect(_mentioned(text), [_isAda]);
    });

    test('goes with its last character', () {
      _tap(text, 7);
      _delete(text);
      expect(text.text, '你好  早');
      expect(text.selection, const TextSelection.collapsed(offset: 3));
      expect(text.mentions, isEmpty);
    });

    test('goes with any part of it', () {
      text.selection = const TextSelection(baseOffset: 1, extentOffset: 5);
      _delete(text);
      expect(text.text, '你 早');
      expect(text.selection, const TextSelection.collapsed(offset: 1));
      expect(text.mentions, isEmpty);
    });

    test('is only text once somebody writes into it', () {
      _tap(text, 5);
      _type(text, 'n');
      expect(text.text, '你好 @Anda 早');
      expect(text.mentions, isEmpty);
    });

    test('is only text once the keyboard corrects it', () {
      _tap(text, 7);
      _type(text, 'Add', instead: 3);
      expect(text.text, '你好 @Add 早');
      expect(text.mentions, isEmpty);
    });

    test('goes with all of the text', () {
      text.clear();
      expect(text.mentions, isEmpty);
      _type(text, '早');
      expect(text.mentions, isEmpty);
    });

    test('gives way to what somebody writes in its place', () {
      text.selection = const TextSelection(baseOffset: 3, extentOffset: 7);
      text.mention(_ben);
      expect(text.text, '你好 @小本  早');
      expect(_mentioned(text), [_isBen]);
    });

    test('makes room for others on both sides', () {
      _tap(text, 0);
      text.mention(_ben);
      _tap(text, text.text.length);
      text.mention(_ben);
      expect(text.text, '@小本 你好 @Ada 早@小本 ');
      expect(_mentioned(text), [_isBen, _isAda, _isBen]);
    });
  });

  test('Two people with the same name stay apart', () {
    final other = _member('other', 'Ada');
    text
      ..mention(_ada)
      ..mention(other);
    expect(text.text, '@Ada @Ada ');
    _tap(text, 4);
    _delete(text);
    expect(text.text, ' @Ada ');
    expect(_mentioned(text), [('@Ada', other.target)]);
  });

  group('Everyone', () {
    test('comes first and leaves the cursor in its place', () {
      _type(text, '明天放假');
      _tap(text, 2);
      text.mentionFirst(_everyone);
      expect(text.text, '@所有人 明天放假');
      expect(text.selection, const TextSelection.collapsed(offset: 7));
      expect(_mentioned(text), [_isEveryone]);
    });

    test('comes before a cursor in an empty field', () {
      text.mentionFirst(_everyone);
      expect(text.selection, const TextSelection.collapsed(offset: 5));
    });

    test('goes again without a trace, and leaves the others', () {
      _type(text, '问 ');
      text.mention(_ada);
      text.mentionFirst(_everyone);
      expect(_mentioned(text), [_isEveryone, _isAda]);
      text.forget(_everyone.target);
      expect(text.text, '问 @Ada ');
      expect(text.selection, const TextSelection.collapsed(offset: 7));
      expect(_mentioned(text), [_isAda]);
    });

    test('goes wherever it is', () {
      _type(text, '通知：');
      text
        ..mention(_everyone)
        ..mention(_ada)
        ..mention(_everyone);
      _delete(text);
      expect(text.text, '通知：@所有人 @Ada @所有人');
      text.forget(_everyone.target);
      expect(text.text, '通知：@Ada ');
      expect(_mentioned(text), [_isAda]);
    });
  });

  group('A text that comes back', () {
    test('has its mentions', () {
      _type(text, '你好 ');
      text.mention(_ada);
      final (written, mentions) = (text.text, text.mentions);
      text.clear();
      text.putBack(written, mentions);
      expect(text.text, '你好 @Ada ');
      expect(text.selection, const TextSelection.collapsed(offset: 8));
      expect(_mentioned(text), [_isAda]);
      expect(text.asks, isFalse);
    });

    test('goes before what was written since', () {
      text.mention(_ada);
      final (written, mentions) = (text.text, text.mentions);
      text.clear();
      _type(text, '还有');
      text.mention(_ben);
      text.putBack(written, mentions);
      expect(text.text, '@Ada \n还有@小本 ');
      expect(_mentioned(text), [_isAda, _isBen]);
    });
  });

  test('Tells once what changed, when the mentions are right', () {
    _type(text, '@');
    final heard = <(String, int)>[];
    text.addListener(() => heard.add((text.text, text.mentions.length)));
    text.mention(_ada);
    _tap(text, 4);
    _delete(text);
    expect(heard, [('@Ada ', 1), ('@Ada ', 1), (' ', 0)]);
  });
}
