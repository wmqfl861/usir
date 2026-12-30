// SPDX-License-Identifier: AGPL-3.0-only

// Reports in the mock core, as core/usir-ffi/src/api/community.rs ("Reports
// to the owner and admins") and core/usir-ffi/src/api/reports.rs document:
// whoever is reported does not get the report, nor does the user; it is
// held back from people the phone is not sure of; the owner and admins have
// a list of those that came in, for as long as they are that; and the
// operators who get a report are those that the user was shown.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/list_changes.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_directory.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';

const _me = '@me:usir.test';
const _owner = '@owner:usir.test';
const _ann = '@ann:usir.test';
const _bob = '@bob:usir.test';
const _eve = '@eve:hs2.usir.test';
const _new = '@new:usir.test';
const _now = 1797465600000;
const _day = 24 * 3600 * 1000;

const _spamInGeneral = ChannelMessage(channel: 'general', messageId: 'spam');

Matcher _throwsCode(String code) =>
    throwsA(isA<UsirError>().having((e) => e.code, 'code', code));

final _isForbidden = _throwsCode('M_FORBIDDEN');
final _isInvalid = _throwsCode('USIR_CLIENT_INVALID_INPUT');
final _isNotFound = _throwsCode('USIR_CLIENT_NOT_FOUND');

MessageView _message(
  String id, {
  String? from,
  bool outgoing = false,
  MessageContent content = const MessageContent.text(text: 'x', mentions: []),
}) => MessageView(
  messageId: id,
  sender: from == null ? null : MessageSender(memberId: from),
  outgoing: outgoing,
  sentAtMs: _now,
  content: content,
  mentionsMe: false,
  actions: const [],
);

/// An open community of [server] with Owner, the admins Ann and Bob, Eve,
/// and the user as [role]. In its general channel are a message of Eve's
/// ("spam"), one of the user's ("mine"), one that was taken back ("gone"),
/// one for whose sender nobody vouches ("odd") and one of somebody that the
/// member list does not have ("old").
class _World {
  _World({
    CommunityRole role = CommunityRole.member,
    this.server = 'usir.test',
    DirectoryListing? listing,
  }) {
    community = MockCommunity(
      CommunityView(
        communityId: 'reading',
        serverName: server,
        name: '读书会',
        state: const CommunityState.member(),
        role: role,
        joinMode: JoinMode.open,
        settings: MockCommunity.copySettings(
          MockCommunity.defaultSettings,
          listing: () => listing,
        ),
        channels: const [
          ChannelView(
            key: 'general',
            name: '综合聊天',
            kind: ChannelKind.chat,
            order: 0,
            roomId: '!general',
            access: ChannelAccess.joined(history: HistoryAccess.full()),
            unread: 0,
          ),
        ],
        unread: 0,
        actions: MockCommunity.actionsFor(role, JoinMode.open),
        applications: 0,
        hints: const [],
      ),
      clock: () => now,
    );
    eve = community.memberJoined(_eve, name: 'Eve');
    me = community.memberJoined(_me, name: 'Me', role: role);
    ann = community.memberJoined(_ann, name: 'Ann', role: CommunityRole.admin);
    bob = community.memberJoined(_bob, name: 'Bob', role: CommunityRole.admin);
    owner = role == CommunityRole.owner
        ? me
        : community.memberJoined(
            _owner,
            name: 'Owner',
            role: CommunityRole.owner,
          );
    community.channels['general'] = MockConversation(
      '!general',
      items: [
        for (final message in [
          _message('spam', from: eve),
          _message('mine', outgoing: true),
          _message(
            'gone',
            from: eve,
            content: const MessageContent.recalled(by: RecalledBy.sender),
          ),
          _message(
            'odd',
            content: const MessageContent.unvouched(
              reason: UnvouchedReason.notEncrypted,
            ),
          ),
          _message('old', from: 'h-long-gone'),
        ])
          TimelineItem.message(message: message),
      ],
    );
  }

  final String server;
  int now = _now;
  late final MockCommunity community;
  late final String eve;
  late final String me;
  late final String ann;
  late final String bob;
  late final String owner;

  MockCommunityReports get reports => community.reports;

  Future<List<String?>> recipients(ReportTarget target) async => [
    for (final person in await community.reportRecipients(target: target))
      person.displayName,
  ];

  Future<SentReport> report(
    ReportTarget target, {
    ReportReason reason = ReportReason.spam,
    String? comment,
  }) => community.report(target: target, reason: reason, comment: comment);
}

ReportTarget _member(String handle) => ReportTarget.member(handle: handle);

ReportTarget _inGeneral(String id) => ReportTarget.message(
  message: ChannelMessage(channel: 'general', messageId: id),
);

/// Whom [report] is for and how far it is with each of them.
Map<String?, ReportDelivery> _deliveries(SentReport report) => {
  for (final recipient in report.recipients)
    recipient.person.displayName: recipient.delivery,
};

/// What a page has of the reports that came in.
List<ReceivedReport> _inbox(MockCommunity community) {
  final items = <ReceivedReport>[];
  community.receivedReports().listen((batch) {
    for (final change in batch) {
      applyReceivedReportChange(items, change);
    }
  });
  return items;
}

void main() {
  setUpAll(installThrowingCore);

  group('a report to the owner and admins', () {
    test('goes to all of them but whoever is reported and the user', () async {
      final world = _World();
      expect(await world.recipients(_member(world.eve)), [
        'Owner',
        'Ann',
        'Bob',
      ]);
      expect(await world.recipients(_member(world.ann)), ['Owner', 'Bob']);
      expect(await world.recipients(_member(world.owner)), ['Ann', 'Bob']);
      expect(await world.recipients(_inGeneral('spam')), [
        'Owner',
        'Ann',
        'Bob',
      ]);

      final admin = _World(role: CommunityRole.admin);
      expect(await admin.recipients(_member(admin.eve)), [
        'Owner',
        'Ann',
        'Bob',
      ]);

      // Somebody invited is no admin yet, whatever the role says.
      world.community.memberLeft(world.ann);
      final invited = world.community.memberInvited(_new, name: 'New');
      world.community.updateMember(
        MockCommunity.copyMember(
          world.community.memberOrGone(invited)!,
          role: CommunityRole.admin,
        ),
      );
      expect(await world.recipients(_member(world.eve)), ['Owner', 'Bob']);
      final report = await world.report(_member(invited));
      expect(report.reported?.displayName, 'New');
      expect(report.reported?.role, isNull);
    });

    test('is about somebody else and something that is there', () async {
      final world = _World();
      expect(world.recipients(_member(world.me)), _isInvalid);
      expect(world.report(_member(world.me)), _isInvalid);
      expect(world.report(_inGeneral('mine')), _isInvalid);
      expect(world.recipients(_member('nobody')), _isNotFound);
      expect(world.report(_inGeneral('nothing')), _isNotFound);
      expect(
        world.report(
          const ReportTarget.message(
            message: ChannelMessage(channel: 'files', messageId: 'spam'),
          ),
        ),
        _isNotFound,
      );
      expect(world.report(_member(world.eve), comment: 'x' * 1001), _isInvalid);
      await pumpEventQueue();
      expect(world.reports.sent, isEmpty);

      // Also about somebody who has left, and about what was taken back.
      world.community.memberLeft(world.eve);
      final left = await world.report(_member(world.eve));
      expect(left.reported?.displayName, 'Eve');
      expect(left.reported?.role, isNull);
      final gone = await world.report(_inGeneral('gone'));
      expect(gone.reported?.handle, world.eve);
    });

    test('says who, what and why, and no account to a member', () async {
      final world = _World();
      final report = await world.report(
        _inGeneral('spam'),
        reason: ReportReason.scam,
        comment: '  让大家转账  ',
      );
      expect(report.message, _spamInGeneral);
      expect(report.reason, ReportReason.scam);
      expect(report.comment, '让大家转账');
      expect(report.sentAtMs, _now);
      expect(report.reported?.handle, world.eve);
      expect(report.reported?.role, CommunityRole.member);
      expect(report.reported?.userId, isNull);
      expect(
        report.recipients.map((r) => r.person.userId),
        everyElement(isNull),
      );

      final plain = await world.report(_member(world.eve), comment: '  ');
      expect(plain.message, isNull);
      expect(plain.comment, isNull);
      // A thousand characters, however long they are in memory.
      final long = await world.report(
        _member(world.eve),
        comment: '😀' * MockCommunityReports.maxCommentLength,
      );
      expect(long.comment!.runes, hasLength(1000));

      // Nobody vouches for who wrote it, so nobody is accused.
      final odd = await world.report(_inGeneral('odd'));
      expect(odd.reported, isNull);
      expect(odd.recipients, hasLength(3));
      final old = await world.report(_inGeneral('old'));
      expect(old.reported?.handle, 'h-long-gone');
      expect(old.reported?.role, isNull);

      final admin = _World(role: CommunityRole.admin);
      final seen = await admin.report(_member(admin.eve));
      expect(seen.reported?.userId, _eve);
      expect(seen.recipients.first.person.userId, _owner);
    });

    test('is for members, and needs somebody to go to', () async {
      final world = _World();
      world.community
        ..memberLeft(world.ann)
        ..memberLeft(world.bob);
      expect(await world.recipients(_member(world.owner)), isEmpty);
      expect(
        world.report(_member(world.owner)),
        _throwsCode('USIR_COMMUNITY_REPORT_NO_RECIPIENT'),
      );

      world.community.out(const CommunityState.left());
      expect(world.recipients(_member(world.eve)), _isForbidden);
      expect(world.report(_member(world.eve)), _isForbidden);
    });

    test('can be sent twenty times a day', () async {
      final world = _World();
      for (var i = 0; i < MockCommunityReports.perDay; i++) {
        world.now += 1000;
        await world.report(_member(world.eve));
      }
      final tooMany = throwsA(
        isA<UsirError>()
            .having((e) => e.code, 'code', 'USIR_COMMUNITY_TOO_MANY_REPORTS')
            .having((e) => e.kind, 'kind', ErrorKind.rateLimited),
      );
      expect(world.report(_member(world.eve)), tooMany);
      world.now = _now + 1000 + _day - 1;
      expect(world.report(_member(world.eve)), tooMany);
      world.now++;
      await world.report(_member(world.eve));
      expect(world.reports.sent, hasLength(MockCommunityReports.perDay + 1));
    });

    test('waits without a network, and stops once somebody has it', () async {
      final world = _World();
      final lists = <List<SentReport>>[];
      world.community.sentReports().listen(lists.add);
      world.reports.online = false;
      final report = await world.report(_member(world.eve));
      expect(report.state, SentReportState.pending);
      expect(
        _deliveries(report).values,
        everyElement(const ReportDelivery.waiting()),
      );

      world.reports.online = true;
      await pumpEventQueue();
      expect(
        _deliveries(lists.last.single).values,
        everyElement(const ReportDelivery.sent()),
      );

      world.reports.confirm(report.reportId, _bob);
      await pumpEventQueue();
      expect(lists.last.single.state, SentReportState.arrived);
      expect(_deliveries(lists.last.single), {
        'Owner': const ReportDelivery.sent(),
        'Ann': const ReportDelivery.sent(),
        'Bob': const ReportDelivery.arrived(),
      });
      expect(() => world.reports.giveUp(report.reportId), throwsStateError);
      expect(
        () => world.reports.confirm(report.reportId, _eve),
        throwsStateError,
      );
      expect(() => world.reports.giveUp('nothing'), _isNotFound);

      // Whoever has it does not wait for a network.
      final before = _deliveries(lists.last.single);
      world.reports.online = true;
      expect(_deliveries(world.reports.sent.single), before);
    });

    test('is told of again only when something changed', () async {
      final world = _World();
      final invited = world.community.memberInvited(_new, name: 'New');
      await world.report(_member(invited));
      final roles = <CommunityRole?>[];
      world.community.sentReports().listen(
        (reports) => roles.add(reports.single.reported?.role),
      );
      await pumpEventQueue();
      expect(roles, [null]);
      world.reports.online = true;
      world.community.memberJoined('@other:usir.test', name: 'Other');
      await pumpEventQueue();
      expect(roles, [null]);

      world.community.memberJoined(_new, name: 'New');
      await pumpEventQueue();
      expect(roles, [null, CommunityRole.member]);
      final joined = world.community.memberOrGone(invited)!;
      world.community.updateMember(
        MockCommunity.copyMember(joined, displayName: () => 'New B.'),
      );
      await pumpEventQueue();
      expect(roles, [null, CommunityRole.member, CommunityRole.member]);
      expect(world.reports.sent.single.reported?.displayName, 'New B.');
    });

    test('that nobody confirms ends, and goes when the user says so', () async {
      final world = _World();
      final first = await world.report(_member(world.eve));
      final second = await world.report(_inGeneral('spam'));
      expect(world.reports.sent, [second, first]);

      world.reports.giveUp(first.reportId);
      expect(world.reports.sent.last.state, SentReportState.unanswered);
      await world.community.dismissReport(reportId: first.reportId);
      expect(world.reports.sent, [second]);
      await world.community.dismissReport(reportId: first.reportId);
      expect(world.reports.sent, [second]);
    });

    test('is held back from somebody the phone is not sure of', () async {
      final world = _World();
      world.community.identityProblems
        ..[_ann] = MockCommunityErrors.identityChanged
        ..[_bob] = MockCommunityErrors.identityWarning;
      final report = await world.report(_member(world.eve));
      expect(_deliveries(report), {
        'Owner': const ReportDelivery.sent(),
        'Ann': const ReportDelivery.heldBack(
          error: MockCommunityErrors.identityChanged,
        ),
        'Bob': const ReportDelivery.heldBack(
          error: MockCommunityErrors.identityWarning,
        ),
      });

      // Only what the user can answer can be confirmed.
      final confirm = world.community.confirmRecipient;
      expect(confirm(handle: world.bob), _isNotFound);
      expect(confirm(handle: world.owner), _isNotFound);
      expect(confirm(handle: 'nobody'), _isNotFound);
      await confirm(handle: world.ann);
      final now = _deliveries(world.reports.sent.single);
      expect(now['Ann'], const ReportDelivery.sent());
      expect(now['Bob'], isA<ReportDelivery_HeldBack>());
      expect(confirm(handle: world.ann), _isNotFound);
    });

    test('goes to the one whom the user confirms, and to no other', () async {
      final world = _World();
      final first = await world.report(_member(world.eve));
      world.reports.confirm(first.reportId, _ann);
      const changed = MockCommunityErrors.identityChanged;
      world.community.identityProblems
        ..[_ann] = changed
        ..[_bob] = changed;
      await world.report(_inGeneral('spam'));
      // Bob uses his own again, which the phone does not know yet.
      world.community.identityProblems.remove(_bob);

      await world.community.confirmRecipient(handle: world.ann);
      expect(_deliveries(world.reports.sent.first), {
        'Owner': const ReportDelivery.sent(),
        'Ann': const ReportDelivery.sent(),
        'Bob': const ReportDelivery.heldBack(error: changed),
      });
      expect(
        _deliveries(world.reports.sent.last)['Ann'],
        const ReportDelivery.arrived(),
      );
    });

    test('is no longer for an admin who left without it', () async {
      final world = _World();
      world.community.identityProblems[_ann] =
          MockCommunityErrors.identityChanged;
      final report = await world.report(_member(world.eve));
      world.community
        ..memberLeft(world.ann)
        ..memberLeft(world.bob);
      expect(_deliveries(world.reports.sent.single), {
        'Owner': const ReportDelivery.sent(),
        'Bob': const ReportDelivery.sent(),
      });
      // The question about her can still be answered; nothing goes out.
      await world.community.confirmRecipient(handle: world.ann);
      expect(_deliveries(world.reports.sent.single), hasLength(2));

      // Bob's phone had it before he left.
      world.reports.confirm(report.reportId, _bob);
      expect(world.reports.sent.single.state, SentReportState.arrived);
      world.community.memberLeft(world.eve);
      expect(_deliveries(world.reports.sent.single).keys, ['Owner', 'Bob']);
    });

    test('shows people as they are now', () async {
      final world = _World();
      await world.report(_member(world.eve));
      final ann = world.community.memberOrGone(world.ann)!;
      world.community
        ..updateMember(
          MockCommunity.copyMember(ann, displayName: () => 'Ann B.'),
        )
        ..memberLeft(world.eve)
        ..memberLeft(world.bob);
      final report = world.reports.sent.single;
      expect(report.reported?.displayName, 'Eve');
      expect(report.reported?.role, isNull);
      expect(_deliveries(report).keys, ['Owner', 'Ann B.', 'Bob']);
      expect(report.recipients.last.person.role, isNull);

      // An admin sees which accounts they are.
      world.community.current = MockCommunity.copyView(
        world.community.current,
        role: CommunityRole.admin,
      );
      expect(world.reports.sent.single.reported?.userId, _eve);
    });
  });

  group('the reports that came in', () {
    test('are for the owner and admins, the latest first', () async {
      final world = _World(role: CommunityRole.admin);
      final inbox = _inbox(world.community);
      final first = world.reports.receive(
        reporter: world.eve,
        target: _member(world.ann),
        reason: ReportReason.harassment,
        comment: '一直私信我',
        sentAtMs: _now - 5000,
      );
      world.now += 1000;
      final second = world.reports.receive(
        reporter: world.ann,
        target: _inGeneral('spam'),
      );
      await pumpEventQueue();
      expect(inbox.map((r) => r.reportId), [second, first]);
      final ReceivedReport(:reporter, :reported, :message, :reason) =
          inbox.last;
      expect(reporter.userId, _eve);
      expect(reported?.displayName, 'Ann');
      expect(message, isNull);
      expect(reason, ReportReason.harassment);
      expect(inbox.last.comment, '一直私信我');
      expect(inbox.last.sentAtMs, _now - 5000);
      expect(inbox.last.receivedAtMs, _now);
      expect(inbox.first.message, _spamInGeneral);
      expect(inbox.first.reported?.handle, world.eve);
      expect(inbox.first.sentAtMs, _now + 1000);
      expect(inbox.map((r) => r.unconfirmed), [false, false]);
      expect(inbox.map((r) => r.done), [false, false]);

      final member = _World();
      expect(
        () => member.reports.receive(
          reporter: member.eve,
          target: _member(member.ann),
        ),
        throwsStateError,
      );
      final none = _inbox(member.community);
      await pumpEventQueue();
      expect(none, isEmpty);
    });

    test('say when only the reporter knows of the message', () async {
      final world = _World(role: CommunityRole.admin);
      final inbox = _inbox(world.community);
      const gone = ChannelMessage(channel: 'general', messageId: 'gone');
      final id = world.reports.receive(
        reporter: world.ann,
        target: const ReportTarget.message(message: gone),
        claimedSender: world.eve,
      );
      await world.community.setReportDone(reportId: id, done: true);
      await pumpEventQueue();
      expect(inbox.single.unconfirmed, isTrue);
      expect(inbox.single.reported?.handle, world.eve);
      expect(inbox.single.message, gone);
    });

    test('are done when the user says so, or not after all', () async {
      final world = _World(role: CommunityRole.owner);
      final inbox = _inbox(world.community);
      final id = world.reports.receive(
        reporter: world.eve,
        target: _member(world.ann),
      );
      var batches = 0;
      world.community.receivedReports().listen((_) => batches++);
      final set = world.community.setReportDone;
      await set(reportId: id, done: true);
      await set(reportId: id, done: true);
      await pumpEventQueue();
      expect(inbox.single.done, isTrue);
      expect(batches, 2);
      await set(reportId: id, done: false);
      await pumpEventQueue();
      expect(inbox.single.done, isFalse);
      expect(set(reportId: 'nothing', done: true), _isNotFound);
    });

    test('follow the people in them', () async {
      final world = _World(role: CommunityRole.admin);
      world.reports.receive(reporter: world.eve, target: _member(world.ann));
      final inbox = _inbox(world.community);
      world.community.memberLeft(world.eve);
      await pumpEventQueue();
      expect(inbox.single.reporter.role, isNull);
      expect(inbox.single.reporter.displayName, 'Eve');
      expect(inbox.single.reported?.role, CommunityRole.admin);
    });

    test('are gone for good with the role', () async {
      final world = _World(role: CommunityRole.admin);
      world.reports.receive(reporter: world.eve, target: _member(world.ann));
      final inbox = _inbox(world.community);
      final view = world.community.current;
      world.community.current = MockCommunity.copyView(
        view,
        role: CommunityRole.member,
      );
      await pumpEventQueue();
      expect(inbox, isEmpty);
      world.community.current = view;
      await pumpEventQueue();
      expect(inbox, isEmpty);
      expect(world.reports.received, isEmpty);

      world.reports.receive(reporter: world.eve, target: _member(world.ann));
      world.community.out(const CommunityState.left());
      await pumpEventQueue();
      expect(inbox, isEmpty);
    });
  });

  group('a report to the operators', () {
    const listing = DirectoryListing(
      listed: true,
      category: 'books',
      tags: ['读书'],
      lang: 'zh-Hans',
    );
    const card = DirectoryCard(
      communityId: 'games',
      serverName: 'hs3.usir.test',
      name: '桌游',
      category: 'games',
      tags: [],
      lang: 'zh',
      joinMode: JoinMode.open,
      memberCount: 5,
      updatedAtMs: _now,
    );

    /// The core of the user, who is in [world]'s community, finds the
    /// community `walks` by its link and `games` in the directory, and has a
    /// chat with Eve and one with somebody from a member list.
    MockUsirApp core(_World world) => MockUsirApp(
      communities: MockCommunitiesApi(
        communities: [world.community],
        previews: {
          'walks': const CommunityPreview(
            communityId: 'walks',
            serverName: 'hs2.usir.test',
            name: '散步',
            memberCount: 3,
            maxMembers: 5000,
            joinMode: JoinMode.open,
          ),
        },
      ),
      directory: MockDirectoryApi(cards: [card]),
      chats: MockChatsApi(
        chats: [
          const ChatSummary(
            chatId: 'eve',
            peerUserId: _eve,
            state: ChatState.active,
            unreadCount: 0,
            muted: false,
            blocked: false,
            alerts: [],
          ),
          const ChatSummary(
            chatId: 'hidden',
            state: ChatState.incoming,
            unreadCount: 0,
            muted: false,
            blocked: false,
            alerts: [],
          ),
        ],
      ),
    );

    OperatorReportTarget community(
      String id, [
      List<ChannelMessage> messages = const [],
    ]) => OperatorReportTarget.community(communityId: id, messages: messages);

    OperatorReportTarget chat(
      String id, {
      List<String> messages = const [],
      bool note = false,
    }) =>
        OperatorReportTarget.chat(chatId: id, messageIds: messages, note: note);

    Future<List<String>> shown(
      MockUsirApp core,
      OperatorReportTarget target, {
      bool forward = true,
    }) async => [
      for (final OperatorRecipient(:kind, :serverName)
          in await core.reports().recipients(target: target, forward: forward))
        '${kind.name} $serverName',
    ];

    test('goes to the own server, the other one and the directory', () async {
      final here = core(_World());
      expect(await shown(here, community('reading')), ['ownServer usir.test']);

      final there = core(_World(server: 'hs2.usir.test', listing: listing));
      const directory = 'directory directory.usir.test';
      expect(await shown(there, community('reading')), [
        'ownServer usir.test',
        'communityServer hs2.usir.test',
        directory,
      ]);
      // The project hears of a listed community in any case.
      expect(await shown(there, community('reading'), forward: false), [
        'ownServer usir.test',
        directory,
      ]);
      expect(await shown(there, community('walks')), [
        'ownServer usir.test',
        'communityServer hs2.usir.test',
      ]);
      expect(await shown(there, community('games')), [
        'ownServer usir.test',
        'communityServer hs3.usir.test',
        directory,
      ]);
      there.reportsApi.blockedServers.add('hs3.usir.test');
      expect(await shown(there, community('games')), [
        'ownServer usir.test',
        directory,
      ]);
      expect(
        shown(there, community('nothing')),
        _throwsCode('USIR_GOVERNANCE_TARGET_INVALID'),
      );

      expect(await shown(there, chat('eve')), [
        'ownServer usir.test',
        'peerServer hs2.usir.test',
      ]);
      expect(await shown(there, chat('eve'), forward: false), [
        'ownServer usir.test',
      ]);
      expect(await shown(there, chat('hidden')), ['ownServer usir.test']);
      there.reportsApi.peerServers['hidden'] = 'hs2.usir.test';
      expect(await shown(there, chat('hidden')), [
        'ownServer usir.test',
        'peerServer hs2.usir.test',
      ]);
      expect(shown(there, chat('nothing')), _isNotFound);
      expect(there.reportsApi.taken, isEmpty);
    });

    test('takes the messages along that the user picked', () async {
      final its = core(_World());
      its.chatsApi.conversations['eve'] = MockConversation(
        'eve',
        items: [
          for (final message in [
            _message('hello', from: 'peer'),
            _message('direct', from: 'peer'),
          ])
            TimelineItem.message(message: message),
        ],
      );
      its.reportsApi.checks['direct'] = EvidenceResult.unverified;

      final about = OperatorReport(
        target: community('reading', [
          _spamInGeneral,
          const ChannelMessage(channel: 'general', messageId: 'gone'),
        ]),
        reason: ReportReason.scam,
        comment: '骗人转账',
        forward: true,
      );
      final receipt = await its.reports().submit(report: about);
      expect(receipt.reportId, 'mock-operator-report-1');
      expect(receipt.recipients.single.kind, OperatorKind.ownServer);
      expect(receipt.messages, const [
        EvidenceCheck(messageId: 'spam', result: EvidenceResult.verified),
        EvidenceCheck(messageId: 'gone', result: EvidenceResult.failed),
      ]);
      expect(its.reportsApi.taken, [about]);

      final harassed = await its.reports().submit(
        report: OperatorReport(
          target: chat('eve', messages: ['direct', 'hello']),
          reason: ReportReason.harassment,
          forward: false,
        ),
      );
      expect(harassed.recipients.single.kind, OperatorKind.ownServer);
      expect(harassed.messages.map((m) => m.result), [
        EvidenceResult.unverified,
        EvidenceResult.verified,
      ]);
    });

    test('takes along the note of a request that waits', () async {
      final its = core(_World());
      final MockUsirApp(:chatsApi, :reportsApi) = its;
      Future<OperatorReceipt> submit(String chatId, [int messages = 0]) =>
          its.reports().submit(
            report: OperatorReport(
              target: chat(
                chatId,
                messages: List.filled(messages, 'first'),
                note: true,
              ),
              reason: ReportReason.scam,
              forward: true,
            ),
          );
      final asked = chatsApi.receiveRequest(from: _new, note: '加我赚钱')!;
      chatsApi.conversations[asked] = MockConversation(
        asked,
        items: [TimelineItem.message(message: _message('first', from: 'peer'))],
      );
      // The receipt does not list it: no server can check it.
      final receipt = await submit(asked);
      expect(receipt.messages, isEmpty);
      expect((await submit(asked, 19)).messages, hasLength(19));
      expect(submit(asked, 20), _isInvalid);

      final without = chatsApi.receiveRequest(from: _bob)!;
      expect(submit(without), _isNotFound);
      expect(submit('nothing'), _isNotFound);
      final own = await chatsApi.startChat(
        chat: const NewChat(
          target: ChatTarget.user(userId: _ann),
          note: '你好',
          noteViaServerConfirmed: true,
        ),
      );
      expect(submit(own), _isInvalid);
      // From then on the note is a message of the conversation.
      await chatsApi.acceptRequest(chatId: asked, hideIp: false);
      expect(submit(asked), _isNotFound);
      await pumpEventQueue();
      expect(reportsApi.taken, hasLength(2));
    });

    test('is refused with nothing sent', () async {
      final its = core(_World());
      Future<OperatorReceipt> submit(
        List<ChannelMessage> messages, {
        String? comment,
        String id = 'reading',
      }) => its.reports().submit(
        report: OperatorReport(
          target: community(id, messages),
          reason: ReportReason.other,
          comment: comment,
          forward: true,
        ),
      );
      ChannelMessage message(String id) =>
          ChannelMessage(channel: 'general', messageId: id);

      expect(submit(const [], comment: 'x' * 1001), _isInvalid);
      expect(submit(List.filled(21, message('spam'))), _isInvalid);
      expect(submit([message('mine')]), _isInvalid);
      expect(submit([message('nothing')]), _isNotFound);
      expect(submit([message('spam')], id: 'walks'), _isNotFound);
      its.reportsApi.differing.add('spam');
      expect(
        submit([message('spam')]),
        throwsA(MockReportErrors.messageDiffers('spam')),
      );
      its.chatsApi.updateChat(
        const ChatSummary(
          chatId: 'eve',
          state: ChatState.active,
          unreadCount: 0,
          muted: false,
          blocked: false,
          alerts: [ChatAlert.peerChoiceNeeded],
        ),
      );
      final aboutNobody = OperatorReport(
        target: chat('eve'),
        reason: ReportReason.other,
        forward: false,
      );
      expect(
        its.reports().submit(report: aboutNobody),
        throwsA(MockChatErrors.identityUnconfirmed),
      );
      expect(
        shown(its, chat('eve')),
        throwsA(MockChatErrors.identityUnconfirmed),
      );
      its.reportsApi.error = MockReportErrors.tooManyToOperators;
      expect(submit(const []), _throwsCode('M_LIMIT_EXCEEDED'));
      its.reportsApi.error = MockErrors.offline;
      expect(submit(const []), _throwsCode('USIR_CLIENT_NETWORK'));
      expect(
        shown(its, community('reading')),
        _throwsCode('USIR_CLIENT_NETWORK'),
      );
      await pumpEventQueue();
      expect(its.reportsApi.taken, isEmpty);

      its.reportsApi.error = null;
      its.reportsApi.differing.clear();
      await submit(const [], comment: 'x' * 1000);
      await submit(List.filled(20, message('spam')));
      expect(its.reportsApi.taken, hasLength(2));
    });

    test(
      'is on the list of the user, with what the operator decides',
      () async {
        var now = _now;
        final its = core(_World());
        final reports = MockReportsApi(
          communities: its.communitiesApi,
          chats: its.chatsApi,
          clock: () => now,
        );
        Future<String> submit(OperatorReportTarget target) async {
          now += 1000;
          final receipt = await reports.submit(
            report: OperatorReport(
              target: target,
              reason: ReportReason.scam,
              forward: true,
            ),
          );
          return receipt.reportId;
        }

        Future<List<HandedInReport>> list() async =>
            (await reports.handedIn())!.items;

        expect(await list(), isEmpty);
        final first = await submit(community('walks'));
        final second = await submit(chat('eve'));
        expect(
          [for (final report in await list()) report.reportId],
          [second, first],
        );
        final [about, walks] = await list();
        expect(about.subject, const HandedInSubject.chat(chatId: 'eve'));
        expect(
          walks.subject,
          const HandedInSubject.community(
            communityId: 'walks',
            serverName: 'hs2.usir.test',
          ),
        );
        expect((walks.reason, walks.atMs), (ReportReason.scam, _now + 1000));
        expect(
          [for (final to in walks.recipients) (to.kind, to.serverName)],
          [
            (OperatorKind.ownServer, 'usir.test'),
            (OperatorKind.communityServer, 'hs2.usir.test'),
          ],
        );
        expect((about.decision, walks.decision), (null, null));

        now += 1000;
        reports.decide(first, OperatorOutcome.nothingWrong);
        expect(
          [for (final report in await list()) report.decision],
          [
            null,
            OperatorDecision(outcome: OperatorOutcome.nothingWrong, atMs: now),
          ],
        );
        // They take it up once more.
        reports.decide(first, null);
        expect((await list()).last.decision, isNull);
        expect(
          () => reports.decide('unknown', OperatorOutcome.other),
          throwsStateError,
        );

        // Without the chat on the phone there is no telling who it was with.
        await its.chats().deleteChat(chatId: 'eve');
        expect((await list()).first.subject, const HandedInSubject.chat());
      },
    );

    test('comes in pages, unless the server is too old', () async {
      final reports = MockReportsApi()..pageSize = 2;
      for (var i = 0; i < 3; i++) {
        reports.own.add(
          HandedInReport(
            reportId: '$i',
            subject: const HandedInSubject.chat(),
            reason: ReportReason.spam,
            atMs: _now - i,
            recipients: const [],
          ),
        );
      }
      final first = (await reports.handedIn())!;
      expect([for (final report in first.items) report.reportId], ['0', '1']);
      final second = (await reports.handedIn(cursor: first.nextCursor))!;
      expect([for (final report in second.items) report.reportId], ['2']);
      expect(second.nextCursor, isNull);
      reports.tells = false;
      expect(await reports.handedIn(), isNull);
      reports.error = MockErrors.offline;
      expect(reports.handedIn(), _throwsCode('USIR_CLIENT_NETWORK'));
    });
  });
}
