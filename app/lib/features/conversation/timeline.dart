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
    this.endsHandedOver = false,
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

  /// Whether what somebody else handed over, which this phone cannot check,
  /// ends with it: a line below it says so.
  final bool endsHandedOver;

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
    endsHandedOver,
  );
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
    final before = index == 0 ? null : items[index - 1];
    final after = index + 1 == items.length ? null : items[index + 1];
    rows.add(
      TimelineRow(
        item: item,
        day: newDay,
        beginsNew: beginsNew,
        leads: newDay != null || beginsNew || !_continues(before, message),
        dated: time != null && _dateOf(time) != day,
        explains: !_explainedBelow(message, _messageOf(after)),
        lastToWait: index == lastToWait,
        endsHandedOver:
            message?.unproven == UnprovenReason.handedOver &&
            _handOverEnds(items, index, complete: complete),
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
    WaitReason.peerChoiceUnknown => true,
    WaitReason.network ||
    WaitReason.peerIdentity ||
    WaitReason.fromBackup => false,
  },
  _ => false,
};

/// Whether the next message after [index] is one that this phone could check
/// itself, or there is none.
bool _handOverEnds(
  List<TimelineItem> items,
  int index, {
  required bool complete,
}) {
  for (final item in items.skip(index + 1)) {
    if (_messageOf(item) case final message?) {
      return message.unproven != UnprovenReason.handedOver;
    }
  }
  return complete;
}
