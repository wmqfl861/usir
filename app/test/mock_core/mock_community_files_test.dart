// SPDX-License-Identifier: AGPL-3.0-only

// The group files and the pinned announcements of the mock of Community
// behave as core/usir-ffi/src/api/community.rs documents: both are messages
// of their channel's conversation and follow it, the latest first; the file
// space counts what the accounts of the user's own server sent, in all
// channels; only the owner and admins see who takes how much, and pin.

import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/list_changes.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';

const _me = '@me:usir.test';
const _now = 1797465600000;
const _gigabyte = 1024 * 1024 * 1024;

Matcher _throwsCode(String code) =>
    throwsA(isA<UsirError>().having((e) => e.code, 'code', code));

ChannelView _channel(
  String key,
  ChannelKind kind,
  int order, {
  bool created = true,
}) => ChannelView(
  key: key,
  name: key,
  kind: kind,
  order: order,
  roomId: created ? '!$key' : null,
  access: created
      ? const ChannelAccess.joined(history: HistoryAccess.full())
      : const ChannelAccess.notJoined(),
  unread: 0,
);

CommunityView _view(CommunityRole role, {bool created = true}) => CommunityView(
  communityId: 'reading',
  serverName: 'usir.test',
  name: '读书会',
  state: const CommunityState.member(),
  role: role,
  joinMode: JoinMode.approval,
  channels: [
    _channel('general', ChannelKind.chat, 0),
    _channel('news', ChannelKind.announcement, 1, created: created),
    _channel('files', ChannelKind.files, 2, created: created),
  ],
  unread: 0,
  actions: MockCommunity.actionsFor(role, JoinMode.approval),
  applications: 0,
  hints: const [],
);

MemberEntry _member(String handle, String user, CommunityRole role) =>
    MemberEntry(
      handle: handle,
      userId: user,
      isMe: user == _me,
      invited: false,
      displayName: handle.substring(2),
      role: role,
      actions: const [],
    );

MessageView _message(String id, MessageContent content, {String from = 'ann'}) {
  final at = _now + int.parse(id.replaceAll(RegExp('[^0-9]'), '')) * 1000;
  return MessageView(
    messageId: id,
    sender: MessageSender(memberId: 'h-$from'),
    outgoing: false,
    sentAtMs: at,
    content: content,
    mentionsMe: false,
    actions: const [],
  );
}

AttachmentInfo _attachment(String name, int? size) => AttachmentInfo(
  name: name,
  size: size == null ? null : BigInt.from(size),
  state: const AttachmentState.remote(),
);

MessageView _file(String id, {String from = 'ann', int? size = 100}) =>
    _message(
      id,
      MessageContent.file(file: _attachment('$id.pdf', size)),
      from: from,
    );

MessageView _text(String id, {String from = 'owner'}) => _message(
  id,
  MessageContent.text(text: id, mentions: []),
  from: from,
);

List<TimelineItem> _items(List<MessageView> messages) => [
  for (final message in messages) TimelineItem.message(message: message),
];

/// The community as [role] sees it, with the conversations of its files and
/// announcements.
({MockCommunity community, MockConversation files, MockConversation news})
_community({
  CommunityRole role = CommunityRole.admin,
  List<MessageView> files = const [],
  List<MessageView> news = const [],
}) {
  final community = MockCommunity(
    _view(role),
    members: [
      _member('h-owner', '@owner:usir.test', CommunityRole.owner),
      _member('h-me', _me, role),
      _member('h-ann', '@ann:usir.test', CommunityRole.member),
      _member('h-bob', '@bob:usir.test', CommunityRole.member),
      _member('h-far', '@far:hs2.usir.test', CommunityRole.member),
    ],
  );
  final its = (
    community: community,
    files: MockConversation('files', items: _items(files), clock: () => _now),
    news: MockConversation('news', items: _items(news)),
  );
  community.channels['files'] = its.files;
  community.channels['news'] = its.news;
  return its;
}

/// What a page has of the group files.
class _Files {
  _Files(Community community) {
    _files = community.groupFiles().listen((batch) {
      batches.add(batch);
      for (final change in batch) {
        applyGroupFileChange(items, change);
      }
    });
    _states = community.groupFilesState().listen(states.add);
    addTearDown(_files.cancel);
    addTearDown(_states.cancel);
  }

  final List<MessageView> items = [];
  final List<List<GroupFileListDiff>> batches = [];
  final List<GroupFilesState> states = [];
  late final StreamSubscription<void> _files;
  late final StreamSubscription<void> _states;

  List<String> get ids => [for (final item in items) item.messageId];
  int? get used => states.last.space?.usedBytes.toInt();
}

/// What a page has of the pinned announcements.
List<List<String>> _pinned(Community community) {
  final shown = <List<String>>[];
  final pins = community.pinnedAnnouncements().listen(
    (pinned) => shown.add([for (final message in pinned) message.messageId]),
  );
  addTearDown(pins.cancel);
  return shown;
}

void main() {
  group('group files', () {
    test('are what the files channel has, the latest first', () async {
      final (:community, :files, news: _) = _community(
        files: [_file('f1'), _text('t2'), _file('f3')],
      );
      final page = _Files(community);
      await pumpEventQueue();
      expect(page.batches.single.single, isA<GroupFileListDiff_Reset>());
      expect(page.ids, ['f3', 'f1']);

      files
        ..receive(_file('f4'))
        ..receive(_text('t5'))
        ..receive(
          _message(
            'x6',
            const MessageContent.unreadable(
              reason: UnreadableReason.keyMissing,
            ),
          ),
        )
        ..receive(
          _message('i7', MessageContent.image(file: _attachment('i.png', 7))),
        )
        ..receive(
          _message(
            'v8',
            MessageContent.voice(
              file: _attachment('v.ogg', 8),
              waveform: Uint8List(0),
            ),
          ),
        );
      // Of one that nobody vouches for only a text says that it is one.
      for (final (id, text) in [('u9', null), ('u10', 'u10')]) {
        const reason = UnvouchedReason.notEncrypted;
        files.receive(
          _message(id, MessageContent.unvouched(reason: reason, text: text)),
        );
      }
      await pumpEventQueue();
      expect(page.ids, ['u9', 'v8', 'i7', 'x6', 'f4', 'f3', 'f1']);
      expect(page.used, 100 * 3 + 7 + 8);

      files.recallByOther('f3', by: RecalledBy.admin);
      await pumpEventQueue();
      expect(page.ids, ['u9', 'v8', 'i7', 'x6', 'f4', 'f1']);
      expect(page.batches.last.single, isA<GroupFileListDiff_Remove>());
      expect(
        await files.openWindow(start: const WindowStart.latest()),
        isNotNull,
      );
      expect(files.message('f3')!.content, isA<MessageContent_Recalled>());
    });

    test('come with older ones once the phone has them', () async {
      final (:community, files: _, news: _) = _community();
      final files = community.channels['files'] = MockConversation(
        'files',
        items: [
          const TimelineItem.gap(id: 'gap', state: GapState.open()),
          ..._items([_file('f9')]),
        ],
        gaps: {
          'gap': _items([_file('f1'), _file('f2')]),
        },
      );
      community.olderFiles = const OlderFiles.loading();
      final page = _Files(community);
      final window = await files.openWindow(start: const WindowStart.latest());
      await window.fillGap(gapId: 'gap');
      community.olderFiles = const OlderFiles.complete();
      await pumpEventQueue();
      expect(page.ids, ['f9', 'f2', 'f1']);
      expect(page.batches, hasLength(2));
      expect(
        [for (final state in page.states) state.older],
        containsAllInOrder(const [OlderFiles.loading(), OlderFiles.complete()]),
      );
    });

    test(
      'list what the user sends, which takes space once it is there',
      () async {
        final (:community, :files, news: _) = _community(files: [_file('f1')]);
        final page = _Files(community);
        final id = await files.send(
          message: const NewMessage(
            content: NewContent.file(path: '/cache/plan.pdf', name: 'plan.pdf'),
          ),
        );
        await pumpEventQueue();
        expect(page.ids, [id, 'f1']);
        expect(page.items.first.sending, const SendState.sending());
        expect(page.used, 100);

        // On its way it takes none, and failed neither.
        final its = MessageContent.file(file: _attachment('plan.pdf', 40));
        files.changeMessage(id, (message) => message.copy(content: its));
        await pumpEventQueue();
        expect(page.used, 100);
        files.setSending(
          id,
          SendState.failed(
            error: MockCommunityErrors.noFileSpace(
              scope: 'member',
              limitBytes: 100,
              usedBytes: 90,
            ),
          ),
        );
        await pumpEventQueue();
        final failed = page.items.first.sending! as SendState_Failed;
        expect(failed.error.code, 'USIR_MEDIA_QUOTA_EXCEEDED');
        expect(failed.error.params!.scope, 'member');
        expect(page.used, 100);
        expect(page.batches.last.single, isA<GroupFileListDiff_Update>());

        files.setSending(id, const SendState.sent());
        await pumpEventQueue();
        expect(page.used, 140);

        // The server has it before the other one.
        files.setTime(id, _now);
        await pumpEventQueue();
        expect(page.ids, ['f1', id]);

        await files.recall(messageId: id);
        await pumpEventQueue();
        expect(page.ids, ['f1']);
        expect(page.used, 100);
      },
    );

    test('and the chats take the space of the server of the user', () async {
      final (:community, :files, news: _) = _community(
        files: [
          _file('f1'),
          _file('f2', from: 'far', size: 5000),
          _file('f3', size: null),
        ],
      );
      final page = _Files(community);
      await pumpEventQueue();
      expect(page.states.single.space!.limitBytes.toInt(), 2 * _gigabyte);
      // Not the one of a member on the other server.
      expect(page.used, 100);

      community
        ..setOtherFiles('h-me', 30)
        ..setOtherFiles('h-far', 70);
      await pumpEventQueue();
      expect(page.used, 130);

      files.recallByOther('f1');
      await pumpEventQueue();
      expect(page.used, 30);

      community.fileSpaceLimit = null;
      await pumpEventQueue();
      expect(page.states.last.space, isNull);
    });

    test('show the owner and admins who takes how much', () async {
      final (:community, files: _, news: _) = _community(
        files: [
          _file('f1', from: 'ann'),
          _file('f2', from: 'owner', size: 250),
          _file('f3', from: 'ann'),
          _file('f4', from: 'far', size: 5000),
          _file('f5', from: 'me', size: null),
        ],
      );
      Future<List<(String, String, int)>> usage() async => [
        for (final entry in await community.fileUsage())
          (entry.handle, entry.userId, entry.usedBytes.toInt()),
      ];
      expect(await usage(), [
        ('h-owner', '@owner:usir.test', 250),
        ('h-ann', '@ann:usir.test', 200),
      ]);

      // The files of somebody who left stay, and with them who sent them.
      community
        ..memberLeft('h-ann')
        ..setOtherFiles('h-ann', 100);
      expect(await usage(), [
        ('h-ann', '@ann:usir.test', 300),
        ('h-owner', '@owner:usir.test', 250),
      ]);

      await community.removeMember(userId: '@bob:usir.test');
      community.setOtherFiles('h-bob', 1);
      expect((await usage()).last, ('h-bob', '@bob:usir.test', 1));

      community.fileUsageError = MockErrors.offline;
      await expectLater(usage(), _throwsCode(MockErrors.offline.code));

      final ordinary = _community(role: CommunityRole.member).community;
      await expectLater(ordinary.fileUsage(), _throwsCode('M_FORBIDDEN'));
    });

    test('come once the server has the channel', () async {
      final community = MockCommunity(
        _view(CommunityRole.owner, created: false),
        members: [_member('h-me', _me, CommunityRole.owner)],
      );
      final page = _Files(community);
      final pins = _pinned(community);
      await expectLater(
        community.pinAnnouncement(messageId: 't1'),
        _throwsCode('USIR_CLIENT_NOT_FOUND'),
      );

      community.current = _view(CommunityRole.owner);
      final files = await community.openChannel(key: 'files');
      final news = await community.openChannel(key: 'news');
      (files as MockConversation).receive(_file('f1'));
      (news as MockConversation).receive(_text('t1'));
      await pumpEventQueue();
      expect(page.ids, ['f1']);
      await community.pinAnnouncement(messageId: 't1');
      await pumpEventQueue();
      expect(pins.last, ['t1']);
    });

    test('say how much there is to who asks for no list', () async {
      final community = _community(files: [_file('f1')]).community;
      final state = await community.groupFilesState().first;
      expect(state.older, const OlderFiles.complete());
      expect(state.space!.usedBytes.toInt(), 100);
    });
  });

  group('pinned announcements', () {
    test('go to everyone, the one pinned last first', () async {
      final (:community, files: _, :news) = _community(
        news: [_text('t1'), _text('t2'), _text('t3')],
      );
      final pins = _pinned(community);
      await community.pinAnnouncement(messageId: 't3');
      await community.pinAnnouncement(messageId: 't1');
      await pumpEventQueue();
      expect(pins, [
        <String>[],
        ['t3'],
        ['t1', 't3'],
      ]);

      // Once more changes nothing, not even the order.
      await community.pinAnnouncement(messageId: 't3');
      await community.unpinAnnouncement(messageId: 't2');
      expect(community.pinned, ['t1', 't3']);

      await community.unpinAnnouncement(messageId: 't1');
      await pumpEventQueue();
      expect(pins.last, ['t3']);

      // Another admin's doing.
      community.pinned = ['t2', 't3'];
      await pumpEventQueue();
      expect(pins.last, ['t2', 't3']);

      news.recallByOther('t3');
      await pumpEventQueue();
      expect(pins.last, ['t2']);
    });

    test('are at most ten, of those that are there', () async {
      final (:community, files: _, :news) = _community(
        news: [for (var i = 1; i <= 12; i++) _text('t$i')],
      );
      for (var i = 1; i <= MockCommunity.maxPinned; i++) {
        await community.pinAnnouncement(messageId: 't$i');
      }
      await expectLater(
        community.pinAnnouncement(messageId: 't11'),
        _throwsCode('USIR_COMMUNITY_TOO_MANY_PINNED'),
      );
      // One that is pinned stays so without a complaint.
      await community.pinAnnouncement(messageId: 't1');

      // One that was deleted leaves its place to another.
      news.recallByOther('t5');
      await community.pinAnnouncement(messageId: 't11');
      final pins = _pinned(community);
      await pumpEventQueue();
      expect(pins.single, hasLength(MockCommunity.maxPinned));
      expect(pins.single.first, 't11');
    });

    test('take only what the announcements channel has', () async {
      final (:community, files: _, :news) = _community(
        files: [_file('f1')],
        news: [_text('t1')],
      );
      final id = await news.send(
        message: const NewMessage(
          content: NewContent.text(text: '周六见', mentions: []),
        ),
      );
      news.recallByOther('t1');
      for (final other in ['f1', 'nope', 't1', id]) {
        await expectLater(
          community.pinAnnouncement(messageId: other),
          _throwsCode('USIR_CLIENT_NOT_FOUND'),
          reason: other,
        );
      }
      news.setSending(id, const SendState.sent());
      await community.pinAnnouncement(messageId: id);
      expect(community.pinned, [id]);
    });

    test('are for the owner and admins to change', () async {
      final its = _community(role: CommunityRole.member, news: [_text('t1')]);
      final community = its.community..pinned = ['t1'];
      final pins = _pinned(community);
      for (final change in [
        community.pinAnnouncement(messageId: 't1'),
        community.unpinAnnouncement(messageId: 't1'),
      ]) {
        await expectLater(change, _throwsCode('M_FORBIDDEN'));
      }
      await pumpEventQueue();
      expect(pins, [
        ['t1'],
      ]);

      final admin = _community(news: [_text('t1')]).community
        ..changeError = MockErrors.offline;
      await expectLater(
        admin.pinAnnouncement(messageId: 't1'),
        _throwsCode(MockErrors.offline.code),
      );
      expect(admin.pinned, isEmpty);
    });
  });

  test('neither list says what a message answers', () async {
    const quote = Quote(messageId: 't0');
    final (:community, files: _, news: _) = _community(
      files: [_file('f1').copy(quote: quote)],
      news: [_text('t1').copy(quote: quote)],
    );
    community.pinned = ['t1'];
    final page = _Files(community);
    final pinned = await community.pinnedAnnouncements().first;
    await pumpEventQueue();
    expect(page.items, [_file('f1')]);
    expect(pinned, [_text('t1')]);
  });
}
