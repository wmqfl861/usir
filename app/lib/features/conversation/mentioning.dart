// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import 'message_text.dart';

/// Somebody whom the user mentions, and what the text calls them.
typedef Mentioned = ({MentionTarget target, String name});

/// A text that the user writes, and whom it mentions.
///
/// A mention moves with the text around it, and is whole or not there:
/// whoever deletes a part of it deletes all of it. Where they write into the
/// middle of one, it is only text from then on.
class MentioningController extends TextEditingController {
  /// Whom the text mentions and where, in the order of the text.
  List<Mention> get mentions => _mentions;
  List<Mention> _mentions = const [];

  /// Whether the user has just written an "@" that a name can follow.
  bool get asks => _asks;
  bool _asks = false;

  @override
  set value(TextEditingValue newValue) {
    if (newValue.text == text) {
      super.value = newValue;
      return;
    }
    final change = _between(text, newValue);
    final (value, mentions) = _follow(change, newValue);
    _put(
      value,
      mentions,
      // A keyboard for Chinese can add what comes before it in one go.
      asks: change.newEnd > change.start && _asksAt(value.text, change.newEnd),
    );
  }

  /// Mentions [who] where the cursor is, in place of what is selected or of
  /// the "@" before it.
  void mention(Mentioned who) {
    final place = selection.isValid
        ? selection
        : TextSelection.collapsed(offset: text.length);
    final asked = place.isCollapsed && _asksAt(text, place.start);
    _replace(asked ? place.start - 1 : place.start, place.end, who);
  }

  /// Mentions [who] before all of the text.
  void mentionFirst(Mentioned who) => _replace(0, 0, who);

  /// Mentions [target] nowhere any more.
  void forget(MentionTarget target) {
    // From the end, so that the places of the others stay right.
    for (final Mention(:start, :end, target: whom) in _mentions.reversed) {
      if (whom != target) continue;
      _replace(start, text.startsWith(' ', end) ? end + 1 : end);
    }
  }

  /// Puts [written], which mentions [mentions], before what the user has
  /// written since.
  void putBack(String written, List<Mention> mentions) {
    final before = text.isEmpty ? written : '$written\n';
    final all = '$before$text';
    _put(
      TextEditingValue(
        text: all,
        selection: TextSelection.collapsed(offset: all.length),
      ),
      [...mentions, for (final since in _mentions) since.moved(before.length)],
    );
  }

  /// Puts a mention of [who] in place of what is between [start] and [end],
  /// or nothing. The cursor stays with the text around it.
  void _replace(int start, int end, [Mentioned? who]) {
    final name = who == null ? '' : '@${who.name}';
    final written = who == null ? '' : '$name ';
    final newEnd = start + written.length;
    final cursor = selection.isValid ? selection.end : text.length;
    final (value, others) = _follow(
      (start: start, oldEnd: end, newEnd: newEnd),
      TextEditingValue(
        text: text.replaceRange(start, end, written),
        selection: TextSelection.collapsed(
          offset: cursor < start
              ? cursor
              : math.max(cursor, end) - end + newEnd,
        ),
      ),
    );
    _put(value, [
      ...others.where((other) => other.start < start),
      if (who != null)
        Mention(start: start, end: start + name.length, target: who.target),
      ...others.where((other) => other.start >= start),
    ]);
  }

  void _put(
    TextEditingValue value,
    List<Mention> mentions, {
    bool asks = false,
  }) {
    _mentions = List.unmodifiable(mentions);
    _asks = asks;
    super.value = value;
  }

  /// [newValue] after [change], without the rest of the mentions that lost a
  /// part, and where the others are in it.
  (TextEditingValue, List<Mention>) _follow(
    _Change change,
    TextEditingValue newValue,
  ) {
    var (:start, :oldEnd, :newEnd) = change;
    final whole = <Mention>[];
    for (final mention in _mentions) {
      if (mention.end <= change.start || mention.start >= change.oldEnd) {
        whole.add(mention);
      } else if (change.start == change.newEnd) {
        start = math.min(start, mention.start);
        oldEnd = math.max(oldEnd, mention.end);
        newEnd = start;
      }
    }
    return (
      start == change.start && oldEnd == change.oldEnd
          ? newValue
          : TextEditingValue(
              text: text.replaceRange(start, oldEnd, ''),
              selection: TextSelection.collapsed(offset: start),
            ),
      [
        for (final mention in whole)
          mention.start < oldEnd ? mention : mention.moved(newEnd - oldEnd),
      ],
    );
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    if (_mentions.isEmpty) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    // What the keyboard may still change is underlined.
    final open = withComposing && value.isComposingRangeValid
        ? value.composing
        : const TextRange.collapsed(0);
    final cuts = {
      0,
      open.start,
      open.end,
      for (final mention in _mentions) ...[mention.start, mention.end],
      text.length,
    }.toList()..sort();
    final mentioned = mentionStyle(context);
    return TextSpan(
      style: style,
      children: [
        for (var index = 1; index < cuts.length; index++)
          _piece(cuts[index - 1], cuts[index], open, mentioned),
      ],
    );
  }

  TextSpan _piece(int start, int end, TextRange open, TextStyle mentioned) =>
      TextSpan(
        text: text.substring(start, end),
        style:
            TextStyle(
              decoration: open.start <= start && end <= open.end
                  ? TextDecoration.underline
                  : null,
            ).merge(
              _mentions.any((other) => other.start <= start && end <= other.end)
                  ? mentioned
                  : null,
            ),
      );
}

extension on Mention {
  Mention moved(int by) =>
      Mention(start: start + by, end: end + by, target: target);
}

/// Whether [text] has an "@" before [cursor] that a name can follow.
bool _asksAt(String text, int cursor) =>
    _openAt.hasMatch(text.substring(0, cursor));

/// One after a letter belongs to a mail address.
final _openAt = RegExp(r'(?<![\w.%+-])[@＠]$');

/// What was between `start` and `oldEnd` of a text has given way to what is
/// between `start` and `newEnd` now.
typedef _Change = ({int start, int oldEnd, int newEnd});

/// What made [after] of [before]. The cursor is where the user changed the
/// text, which tells apart the same name twice in a row.
_Change _between(String before, TextEditingValue after) {
  final text = after.text;
  var (oldEnd, newEnd) = (before.length, text.length);
  if (after.selection.isValid) {
    final rest = text.substring(after.selection.end);
    if (before.endsWith(rest)) {
      oldEnd -= rest.length;
      newEnd -= rest.length;
    }
  }
  var start = 0;
  while (start < oldEnd &&
      start < newEnd &&
      before.codeUnitAt(start) == text.codeUnitAt(start)) {
    start++;
  }
  while (oldEnd > start &&
      newEnd > start &&
      before.codeUnitAt(oldEnd - 1) == text.codeUnitAt(newEnd - 1)) {
    oldEnd--;
    newEnd--;
  }
  return (start: start, oldEnd: oldEnd, newEnd: newEnd);
}
