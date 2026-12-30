// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';

import '../../core_api/generated/api/conversation.dart';

/// One item of a conversation, and what the items around it make of it.
@immutable
class TimelineRow {
  const TimelineRow({
    required this.item,
    this.day,
    this.beginsNew = false,
    this.leads = true,
    this.dated = false,
    this.explains = true,
    this.lastToWait = false,
    this.beginsHandedOver = false,
    this.endsHandedOver,
  });

  /// The item.
  final TimelineItem item;

  /// The day that begins with it: a line above it says which.
  final DateTime? day;

  /// Whether what the user had not read begins with it: a line above it says
  /// so. It is a message, or a gap in which there can be some.
  final bool beginsNew;

  /// Whether it is the first of the messages that one member sent in a row.
  /// Only that one shows the name and the picture.
  final bool leads;

  /// Whether it was sent on another day than the last line above it says, so
  /// that its time needs the date. The servers of others can put any time on
  /// a message of a channel.
  final bool dated;

  /// Whether it says why it has not arrived. Of several messages in a row
  /// of which the same is true only the last one does.
  final bool explains;

  /// Whether it is the last of the messages that go once the peer of a
  /// private chat opens the app. Below that one the user can ask for it.
  final bool lastToWait;

  /// Whether messages begin with it that this phone cannot check, because
  /// somebody else handed them over, while it could with some that come
  /// before: a line above it says so.
  final bool beginsHandedOver;

  /// What a line below it says when it is the last of such messages.
  final HandOverEnd? endsHandedOver;

  /// Names the item among the others of its conversation.
  String get id => timelineItemId(item);

  @override
  bool operator ==(Object other) =>
      other is TimelineRow &&
      (identical(other.item, item) || other.item == item) &&
      other.day == day &&
      other.beginsNew == beginsNew &&
      other.leads == leads &&
      other.dated == dated &&
      other.explains == explains &&
      other.lastToWait == lastToWait &&
      other.beginsHandedOver == beginsHandedOver &&
      other.endsHandedOver == endsHandedOver;

  @override
  int get hashCode => Object.hash(
    item,
    day,
    beginsNew,
    leads,
    dated,
    explains,
    lastToWait,
    beginsHandedOver,
    endsHandedOver,
  );
}

/// How far the messages go that this phone cannot check, up to the last one
/// of them.
enum HandOverEnd {
  /// All that comes before, as far as it is loaded.
  all,

  /// From the last [TimelineRow.beginsHandedOver] on.
  part,
}

/// Names an item among the others of its conversation. The core library
/// counts messages, notes and gaps on their own.
String timelineItemId(TimelineItem item) => switch (item) {
  TimelineItem_Message(:final message) => messageRowId(message.messageId),
  TimelineItem_Note(:final id) => 'note:$id',
  TimelineItem_Gap(:final id) => 'gap:$id',
};

/// The [TimelineRow.id] of a message.
String messageRowId(String messageId) => 'message:$messageId';

/// Whether [item] is what [WindowPlace] calls [id]: a message or a gap, which
/// never have the same ID.
bool isPlace(TimelineItem item, String? id) => switch (item) {
  TimelineItem_Message(:final message) => message.messageId == id,
  TimelineItem_Gap(id: final gapId) => gapId == id,
  TimelineItem_Note() => false,
};

/// How long a member may pause before the next message shows the name again.
const _sameBreath = Duration(minutes: 5);

/// How many messages that this phone could check may stand between others that
/// it could not, and still go with them. In a private chat the peer's phone
/// may have sent just these ones again. Lines around every one would only
/// confuse.
const _fewBetween = 5;

/// The rows for [items], the oldest first. With [firstUnread] begins what the
/// user had not read when the page opened. [complete] says that the last item
/// is the latest of the conversation. [now] is what time it is.
List<TimelineRow> timelineRows(
  List<TimelineItem> items, {
  String? firstUnread,
  required bool complete,
  required DateTime now,
}) {
  final rows = <TimelineRow>[];
  // The day that the last line says. It only moves on: with a time that went
  // back every message in between would get a line of its own.
  DateTime? day;
  final lastToWait = items.lastIndexWhere(_waitsForPeer);
  final (:begins, :ends) = _handedOver(items, complete: complete);
  for (final (index, item) in items.indexed) {
    final time = _timeOf(item);
    DateTime? newDay;
    if (time != null) {
      // A clock that is ahead must not take the days that are still to come.
      final date = _dateOf(time.isAfter(now) ? now : time);
      if (day == null || date.isAfter(day)) newDay = day = date;
    }
    final message = _messageOf(item);
    final beginsNew = isPlace(item, firstUnread);
    final beginsHandedOver = begins.contains(index);
    final isBelowLine =
        newDay != null ||
        beginsNew ||
        beginsHandedOver ||
        ends.containsKey(index - 1);
    final before = index == 0 ? null : items[index - 1];
    final after = index + 1 == items.length ? null : items[index + 1];
    rows.add(
      TimelineRow(
        item: item,
        day: newDay,
        beginsNew: beginsNew,
        leads: isBelowLine || !_continues(before, message),
        dated: time != null && _dateOf(time) != day,
        explains: !_explainedBelow(message, _messageOf(after)),
        lastToWait: index == lastToWait,
        beginsHandedOver: beginsHandedOver,
        endsHandedOver: ends[index],
      ),
    );
  }
  return rows;
}

MessageView? _messageOf(TimelineItem? item) => switch (item) {
  TimelineItem_Message(:final message) => message,
  _ => null,
};

/// When [item] was sent or happened; `null` for a gap.
DateTime? _timeOf(TimelineItem item) {
  final ms = switch (item) {
    TimelineItem_Message(:final message) => message.sentAtMs,
    TimelineItem_Note(:final atMs) => atMs,
    TimelineItem_Gap() => null,
  };
  return ms == null ? null : DateTime.fromMillisecondsSinceEpoch(ms);
}

DateTime _dateOf(DateTime time) => DateTime(time.year, time.month, time.day);

/// Whether [message] goes on where the same member left off [before].
bool _continues(TimelineItem? before, MessageView? message) {
  final last = _messageOf(before);
  if (last == null || message == null) return false;
  final pause = Duration(milliseconds: message.sentAtMs - last.sentAtMs).abs();
  return _hasBubble(last) &&
      _hasBubble(message) &&
      last.outgoing == message.outgoing &&
      last.sender?.memberId == message.sender?.memberId &&
      pause < _sameBreath;
}

/// Whether a message shows in a bubble, and not as a line.
bool _hasBubble(MessageView message) => switch (message.content) {
  MessageContent_Recalled() || MessageContent_Unvouched() => false,
  _ => true,
};

/// Whether the next message says for both why they have not arrived. The
/// question about the server is one for every message.
bool _explainedBelow(MessageView? message, MessageView? next) =>
    message?.sending is! SendState_AsksForServer &&
    message?.sending == next?.sending;

/// Whether [item] is a message that goes, or goes again, once the peer of the
/// private chat opens the app.
bool _waitsForPeer(TimelineItem item) => switch (_messageOf(item)?.sending) {
  SendState_AsksForServer() || SendState_NotReceived() => true,
  SendState_Waiting(:final reason) => switch (reason) {
    WaitReason.myChoice ||
    WaitReason.peerChoice ||
    WaitReason.bothChoices ||
    WaitReason.peerChoiceUnknown ||
    WaitReason.largeFile => true,
    WaitReason.network ||
    WaitReason.peerIdentity ||
    WaitReason.peerDownload ||
    WaitReason.fromBackup => false,
  },
  _ => false,
};

/// At which places of [items] messages begin that somebody else handed over,
/// after some that this phone could check, and at which such ones end. While
/// what comes next is not loaded, that is not an end.
({Set<int> begins, Map<int, HandOverEnd> ends}) _handedOver(
  List<TimelineItem> items, {
  required bool complete,
}) {
  final begins = <int>{};
  final ends = <int, HandOverEnd>{};
  // The last of a part, and what is to be said below it.
  int? last;
  var end = HandOverEnd.all;
  // How many that this phone could check have come since, and whether there
  // was any at all.
  var others = 0;
  var checked = false;
  for (final (index, item) in items.indexed) {
    final message = _messageOf(item);
    if (message == null) continue;
    switch (message.unproven) {
      case null:
        others++;
        checked = true;
      case UnprovenReason.oldBackup:
        // It says so of itself. No line above it may say the opposite.
        if (last != null && others == 0) last = index;
      case UnprovenReason.handedOver:
        if (last == null || others > _fewBetween) {
          if (last != null) ends[last] = end;
          if (checked) begins.add(index);
          end = checked ? HandOverEnd.part : HandOverEnd.all;
        }
        last = index;
        others = 0;
    }
  }
  if (last != null && (complete || others > 0)) ends[last] = end;
  return (begins: begins, ends: ends);
}
