// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import 'l10n/conversation_localizations.dart';

/// The text of a message, with whom it mentions in another colour.
///
/// It is shown as it is: messages have no markup, and what looks like a link
/// is only text.
class MessageText extends StatelessWidget {
  const MessageText({
    super.key,
    required this.text,
    this.mentions = const [],
    this.style,
  });

  /// The text.
  final String text;

  /// Whom it mentions and where.
  final List<Mention> mentions;

  /// How it looks; like running text by default.
  final TextStyle? style;

  @override
  Widget build(BuildContext context) => Text.rich(
    TextSpan(children: mentionSpans(text, mentions, mentionStyle(context))),
    style: style ?? Theme.of(context).textTheme.bodyLarge,
    // As narrow as its longest line, for a bubble that fits.
    textWidthBasis: TextWidthBasis.longestLine,
  );
}

/// The text of a message, or only the beginning of a very long one, with a
/// button that shows all of it.
class ShortenedText extends StatelessWidget {
  const ShortenedText({
    super.key,
    required this.text,
    this.mentions = const [],
    required this.onWhole,
  });

  /// The text.
  final String text;

  /// Whom it mentions and where.
  final List<Mention> mentions;

  /// Shows all of it.
  final VoidCallback onWhole;

  @override
  Widget build(BuildContext context) {
    final beginning = beginningOf(text);
    if (beginning == null) return MessageText(text: text, mentions: mentions);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        MessageText(text: '$beginning…', mentions: mentions),
        UsirButton(
          key: const Key('message.wholeText'),
          label: ConversationLocalizations.of(context).conversationWholeText,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: onWhole,
        ),
      ],
    );
  }
}

/// How a mention looks in a text.
TextStyle mentionStyle(BuildContext context) => TextStyle(
  color: UsirColors.of(context).accent,
  fontWeight: FontWeight.w600,
);

/// [text] in pieces, those of [mentions] in [style]. The places come from
/// other phones: one that is not in the text, or overlaps the one before it,
/// is left out.
List<TextSpan> mentionSpans(
  String text,
  List<Mention> mentions,
  TextStyle style,
) {
  final spans = <TextSpan>[];
  var done = 0;
  for (final Mention(:start, :end) in mentions) {
    if (start < done || end <= start || end > text.length) continue;
    if (start > done) spans.add(TextSpan(text: text.substring(done, start)));
    spans.add(TextSpan(text: text.substring(start, end), style: style));
    done = end;
  }
  if (done < text.length) spans.add(TextSpan(text: text.substring(done)));
  return spans;
}

/// How much of a very long message its bubble shows, in UTF-16 units and in
/// lines that the writer broke.
const _longText = 1200;
const _manyLines = 24;

/// The beginning of a very long [text], for a bubble that does not fill
/// several screens; `null` when all of it fits. A little too much is not
/// worth a page of its own, so it cuts only what is half as long again.
String? beginningOf(String text) {
  var end = text.length;
  if (end > _longText * 3 ~/ 2) end = _wholeCharacters(text, _longText);
  final breaks = '\n'.allMatches(text.substring(0, end)).toList();
  if (breaks.length > _manyLines * 3 ~/ 2) end = breaks[_manyLines - 1].start;
  return end == text.length ? null : text.substring(0, end).trimRight();
}

/// How many units the characters at the beginning of [text] take that fit
/// into [most].
int _wholeCharacters(String text, int most) {
  var length = 0;
  for (final character in text.characters) {
    if (length + character.length > most) break;
    length += character.length;
  }
  // One character can go on for ever; then it is cut where it is.
  return length == 0 ? most : length;
}
