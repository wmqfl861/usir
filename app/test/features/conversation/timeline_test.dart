// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/features/conversation/timeline.dart';

const _ada = MessageSender(memberId: 'ada', name: 'Ada');
const _ben = MessageSender(memberId: 'ben', name: 'Ben');

final _now = DateTime(2026, 7, 1, 14, 30);

TimelineItem _message(
  String id,
  DateTime sentAt, {
  MessageSender? sender = _ada,
  bool outgoing = false,
  MessageContent content = const MessageContent.text(text: '好', mentions: []),
  SendState? sending,
  UnprovenReason? unproven,
}) => TimelineItem.message(
  message: MessageView(
    messageId: id,
    sender: sender,
    outgoing: outgoing,
    sentAtMs: sentAt.millisecondsSinceEpoch,
    content: content,
    mentionsMe: false,
    sending: sending,
    unproven: unproven,
    actions: const [],
  ),
);

TimelineItem _own(String id, SendState sending) => _message(
  id,
  _now,
  sender: const MessageSender(memberId: 'me'),
  outgoing: true,
  sending: sending,
);

TimelineItem _handedOver(String id, DateTime sentAt) =>
    _message(id, sentAt, unproven: UnprovenReason.handedOver);

List<TimelineRow> _rows(
  List<TimelineItem> items, {
  String? firstUnread,
  bool complete = true,
}) => timelineRows(
  items,
  firstUnread: firstUnread,
  complete: complete,
  now: _now,
);

/// The lines about messages that the phone cannot check: `from 1` above the
/// message 1, and below one what the line says, like `2 all`.
List<String> _parts(List<TimelineItem> items, {bool complete = true}) {
  String name(TimelineRow row) => row.id.replaceFirst(messageRowId(''), '');
  return [
    for (final row in _rows(items, complete: complete)) ...[
      if (row.beginsHandedOver) 'from ${name(row)}',
      if (row.endsHandedOver case final end?) '${name(row)} ${end.name}',
    ],
  ];
}

/// What [part] says of each row.
List<T> _each<T>(List<TimelineRow> rows, T Function(TimelineRow row) part) => [
  for (final row in rows) part(row),
];

void main() {
  test('a day begins with its first message', () {
    final rows = _rows([
      _message('1', DateTime(2026, 6, 29, 9)),
      _message('2', DateTime(2026, 6, 29, 23, 59)),
      TimelineItem.note(
        id: '1',
        atMs: DateTime(2026, 6, 30).millisecondsSinceEpoch,
        note: const TimelineNote.chatStarted(),
      ),
      _message('3', DateTime(2026, 6, 30, 8)),
      const TimelineItem.gap(id: '1', state: GapState.open()),
      _message('4', DateTime(2026, 7, 1, 8)),
    ]);

    expect(_each(rows, (row) => row.day), [
      DateTime(2026, 6, 29),
      null,
      DateTime(2026, 6, 30),
      null,
      null,
      DateTime(2026, 7, 1),
    ]);
    expect(_each(rows, (row) => row.dated), everyElement(isFalse));
  });

  test('times that go back do not begin a day once more', () {
    final rows = _rows([
      _message('1', DateTime(2026, 6, 30, 9)),
      _message('2', DateTime(2026, 6, 28, 9)),
      _message('3', DateTime(2026, 6, 30, 9)),
    ]);

    expect(_each(rows, (row) => row.day), [DateTime(2026, 6, 30), null, null]);
    expect(_each(rows, (row) => row.dated), [false, true, false]);
  });

  test('a clock that is ahead takes no day that is still to come', () {
    final rows = _rows([
      _message('1', DateTime(2026, 7, 1, 9)),
      _message('2', DateTime(2027, 1, 1)),
      _message('3', DateTime(2026, 7, 1, 10)),
    ]);

    expect(_each(rows, (row) => row.day), [DateTime(2026, 7, 1), null, null]);
    expect(_each(rows, (row) => row.dated), [false, true, false]);
  });

  test('only the first of what a member says in one breath leads', () {
    DateTime at(int minute) => DateTime(2026, 7, 1, 9, minute);
    final rows = _rows([
      _message('1', at(0)),
      _message('2', at(4)),
      _message('3', at(9)),
      _message('4', at(10), sender: _ben),
      _message('5', at(10), sender: _ben),
      _message('6', at(11)),
    ]);

    expect(_each(rows, (row) => row.leads), [
      true,
      false,
      // Five minutes later.
      true,
      // Somebody else.
      true,
      false,
      true,
    ]);
  });

  test('a line between two messages parts them', () {
    DateTime at(int minute) => DateTime(2026, 6, 30, 23, minute);
    const recalled = MessageContent.recalled(by: RecalledBy.sender);
    const unvouched = MessageContent.unvouched(
      reason: UnvouchedReason.notEncrypted,
    );
    final rows = _rows([
      _message('1', at(50)),
      _message('2', at(51), content: recalled),
      _message('3', at(52)),
      _message('4', at(53), content: unvouched, sender: null),
      _message('5', at(54)),
      TimelineItem.note(
        id: '1',
        atMs: at(55).millisecondsSinceEpoch,
        note: const TimelineNote.encrypted(),
      ),
      _message('6', at(56)),
      _message('7', at(57)),
      _message('8', at(58)),
      _message('9', DateTime(2026, 7, 1)),
    ], firstUnread: '8');

    final leading = [
      for (final row in rows)
        if (row.leads) row.id,
    ];
    expect(
      leading,
      containsAll([
        for (final id in [1, 3, 5, 6, 8, 9]) messageRowId('$id'),
      ]),
    );
    expect(leading, isNot(contains(messageRowId('7'))));
    expect(rows.singleWhere((row) => row.beginsNew).id, messageRowId('8'));
  });

  test('what is new can begin with a gap', () {
    final rows = _rows([
      _message('1', _now),
      TimelineItem.note(
        id: 'gone',
        atMs: _now.millisecondsSinceEpoch,
        note: const TimelineNote.encrypted(),
      ),
      const TimelineItem.gap(id: 'gap', state: GapState.loading()),
      _message('2', _now),
    ], firstUnread: 'gap');
    expect(_each(rows, (row) => row.beginsNew), [false, false, true, false]);
  });

  test('of messages that wait for the same the last one says it', () {
    const offline = SendState.waiting(reason: WaitReason.network);
    const never = SendState.waiting(reason: WaitReason.peerChoice);
    const full = SendState.failed(
      error: UsirError(
        kind: ErrorKind.internal,
        code: 'USIR_ARCHIVE_STORAGE_FULL',
        message: '',
      ),
    );
    final rows = _rows([
      _own('1', offline),
      _own('2', offline),
      _own('3', never),
      _own('4', full),
      _own('5', full),
      _own('6', const SendState.notReceived()),
      _own('7', const SendState.notReceived()),
      _own('8', const SendState.asksForServer()),
      _own('9', const SendState.asksForServer()),
    ]);

    expect(_each(rows, (row) => row.explains), [
      false,
      true,
      true,
      false,
      true,
      false,
      true,
      // Each has a question of its own.
      true,
      true,
    ]);
  });

  test('the last message that the peer can fetch is marked', () {
    const forPeer = [
      SendState.waiting(reason: WaitReason.myChoice),
      SendState.waiting(reason: WaitReason.peerChoice),
      SendState.waiting(reason: WaitReason.bothChoices),
      SendState.waiting(reason: WaitReason.peerChoiceUnknown),
      SendState.waiting(reason: WaitReason.largeFile),
      SendState.asksForServer(),
      SendState.notReceived(),
    ];
    const others = [
      SendState.waiting(reason: WaitReason.network),
      SendState.waiting(reason: WaitReason.peerIdentity),
      SendState.waiting(reason: WaitReason.peerDownload),
      SendState.waiting(reason: WaitReason.fromBackup),
      SendState.sending(),
      SendState.sent(),
      SendState.delivered(),
    ];
    for (final sending in forPeer) {
      final rows = _rows([
        _own('1', forPeer.first),
        _own('2', sending),
        for (final (index, other) in others.indexed) _own('$index o', other),
      ]);
      expect(
        [
          for (final row in rows)
            if (row.lastToWait) row.id,
        ],
        [messageRowId('2')],
        reason: '$sending',
      );
    }
    final rows = _rows([
      for (final (index, other) in others.indexed) _own('$index', other),
    ]);
    expect(rows.where((row) => row.lastToWait), isEmpty);
  });

  test('what was handed over ends with the last of it', () {
    final before = DateTime(2026, 7, 1, 9);
    final items = [
      _handedOver('1', before),
      _handedOver('2', before),
      TimelineItem.note(
        id: '1',
        atMs: before.millisecondsSinceEpoch,
        note: const TimelineNote.member(
          name: 'Ada',
          others: 0,
          change: MemberChange.joined,
          byOperator: false,
        ),
      ),
    ];

    expect(_parts([...items, _message('3', before)]), ['2 all']);
    // Nothing came since.
    expect(_parts(items), ['2 all']);
    // What comes next is not loaded yet.
    expect(_parts(items, complete: false), isEmpty);
  });

  test('a line says where begins what the phone cannot check', () {
    final checked = [
      for (final id in ['1', '2', '3', '4', '5', '6']) _message(id, _now),
    ];
    // What a backup brought, then what came until the next phone was there.
    expect(
      _parts([
        checked.first,
        _handedOver('a', _now),
        _handedOver('b', _now),
        checked.last,
      ]),
      ['from a', 'b part'],
    );
    // One is a part of its own.
    expect(_parts([checked.first, _handedOver('a', _now)]), [
      'from a',
      'a part',
    ]);
    // The peer sent a few again: no lines around every one.
    expect(
      _parts([
        _handedOver('a', _now),
        ...checked.take(5),
        _handedOver('b', _now),
        checked.last,
      ]),
      ['b all'],
    );
    expect(
      _parts([_handedOver('a', _now), ...checked, _handedOver('b', _now)]),
      ['a all', 'from b', 'b part'],
    );
  });

  test('what comes from an old backup says of itself that it does', () {
    final old = _message('old', _now, unproven: UnprovenReason.oldBackup);
    expect(_parts([old]), isEmpty);
    // It is not one that the phone could check.
    expect(_parts([old, _handedOver('a', _now), _message('1', _now)]), [
      'a all',
    ]);
    expect(
      _parts([
        _message('1', _now),
        _handedOver('a', _now),
        old,
        _message('2', _now),
      ]),
      ['from a', 'old part'],
    );
  });

  test('a message below a line shows the name again', () {
    bool leads(List<TimelineItem> items) => _rows(items).last.leads;
    final (checked, handedOver) = (_message('1', _now), _handedOver('a', _now));

    expect(leads([checked, _message('2', _now)]), isFalse);
    expect(leads([checked, handedOver]), isTrue);
    expect(leads([handedOver, checked]), isTrue);
    expect(leads([handedOver, _handedOver('b', _now)]), isFalse);
  });

  test('messages, notes and gaps are named apart', () {
    final rows = _rows([
      _message('1', _now),
      TimelineItem.note(
        id: '1',
        atMs: _now.millisecondsSinceEpoch,
        note: const TimelineNote.encrypted(),
      ),
      const TimelineItem.gap(id: '1', state: GapState.open()),
    ]);

    expect({for (final row in rows) row.id}, hasLength(3));
  });

  test('a row is the same as long as nothing about it changes', () {
    final items = [
      _message('1', DateTime(2026, 6, 30, 9)),
      _message('2', DateTime(2026, 7, 1, 9)),
    ];
    final rows = _rows(items);

    expect(_rows(items), rows);
    expect(_rows(items).first.hashCode, rows.first.hashCode);
    expect(_rows(items, firstUnread: '2').last, isNot(rows.last));
    // The day begins with the message that is the first now.
    expect(_rows(items.sublist(1)).single, rows.last);
  });
}
