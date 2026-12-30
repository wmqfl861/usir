// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/directory.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/list_changes.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

/// The account IDs that U社 gives out (contracts/formats/account-id.md), on the
/// servers of the demo: the official one and one that cannot exist.
final _account = RegExp(
  r'^@(u[a-z2-7]{16}|k[a-z2-7]{32}):'
  '(${RegExp.escape(UsirConstants.officialServerName)}|community\\.example)\$',
);

void main() {
  test('the accounts have the shape of real ones', () {
    final people = DemoPerson.values.map((person) => person.id);
    final members = demoCommunities()
        .expand((community) => community.memberList)
        .map((member) => member.userId!);
    for (final id in [...people, ...members]) {
      expect(id, matches(_account));
    }
    expect(people.toSet(), hasLength(DemoPerson.values.length));
  });

  test('there is a chat in every state, with every alert and message', () {
    final chats = demoChats();
    expect(chats.map((chat) => chat.chatId).toSet(), hasLength(chats.length));
    expect(chats.map((c) => c.state).toSet(), ChatState.values.toSet());
    expect(chats.expand((c) => c.alerts).toSet(), ChatAlert.values.toSet());
    final last = chats.map((c) => c.lastMessage).nonNulls;
    expect(last.map((m) => m.kind).toSet(), PreviewKind.values.toSet());
    expect(last.map((m) => m.path).toSet(), {...MessagePath.values, null});
    final times = [
      for (final chat in chats)
        ?chat.lastMessage?.sentAtMs ?? chat.request?.sentAtMs,
    ];
    expect(times, [...times]..sort((a, b) => b.compareTo(a)));
  });

  test('what the phone knows of the people fits the alerts', () async {
    final core = demoCore();
    for (final chat in demoChats()) {
      final contact = ContactRef.chat(chatId: chat.chatId);
      // The user has to say first who that is.
      if (chat.alerts.contains(ChatAlert.peerChoiceNeeded)) {
        expect(core.securityApi.contacts, isNot(contains(contact)));
        continue;
      }
      final identity = await core.security().contactIdentity(contact: contact);
      final alert = switch (identity.state) {
        ContactIdentityState_Fine() => null,
        ContactIdentityState_Changed() => ChatAlert.identityChanged,
        ContactIdentityState_Unconfirmed() => ChatAlert.peerUnconfirmed,
        ContactIdentityState_Updating() => ChatAlert.identityUpdating,
        ContactIdentityState_NotSetUp() ||
        ContactIdentityState_Unproven() ||
        ContactIdentityState_Warning() => ChatAlert.identityRefused,
      };
      expect(chat.alerts.where((alert) => alert != ChatAlert.extraAccount), [
        ?alert,
      ], reason: chat.chatId);
    }
  });

  test('a voice message can be heard, as long and as loud as it is', () async {
    final chat = demoChats().firstWhere(
      (chat) => chat.lastMessage?.kind == PreviewKind.voice,
    );
    final conversation = await demoCore().chatsApi.openConversation(
      chatId: chat.chatId,
    ) as MockConversation;
    final last = conversation.items.last as TimelineItem_Message;
    final voice = last.message.content as MessageContent_Voice;
    final sound = await conversation.media(messageId: last.message.messageId);
    final samples = sound.skip(44).map((sample) => (sample - 128).abs());
    expect(samples.length, voice.durationMs! * 8);
    expect(samples.reduce(max), closeTo(voice.waveform.reduce(max), 1));
  });

  test('there is a community in every state, role and way to join', () {
    final views = demoCommunities().map((community) => community.current);
    expect(views.map((v) => v.state.runtimeType).toSet(), hasLength(9));
    expect(views.map((v) => v.role).toSet(), CommunityRole.values.toSet());
    expect(views.map((v) => v.joinMode).toSet(), JoinMode.values.toSet());
    expect(
      views.map((v) => v.communityId).toSet(),
      DemoCommunity.values.map((community) => community.id).toSet(),
    );
  });

  test('the lists of a community agree with its view', () async {
    final core = demoCore();
    final hiking = await core.communitiesApi.openCommunity(
      communityId: DemoCommunity.hiking.id,
    );
    final view = await hiking.view().first;
    final applications = <JoinApplication>[];
    for (final change in await hiking.applications().first) {
      applyApplicationChange(applications, change);
    }
    expect(applications, hasLength(view.applications));
    expect(view.hints, contains(const CommunityHint.membersWaiting(count: 1)));
    final members = <MemberEntry>[];
    for (final change in await hiking.members().first) {
      applyMemberChange(members, change);
    }
    expect(members.first.role, CommunityRole.owner);
    expect(members.last.invited, isTrue);
    expect(members.singleWhere((m) => m.isMe).userId, DemoPerson.me.id);
  });

  test('the notices lead to chats and communities that are there', () {
    final notices = demoNotices();
    expect(notices.map((n) => n.kind).toSet(), NoticeKind.values.toSet());
    final chats = demoChats().map((chat) => chat.chatId);
    for (final notice in notices) {
      switch (notice.kind) {
        case NoticeKind.dmRequest || NoticeKind.identityChanged:
          expect(chats, contains(notice.subjectId));
        case NoticeKind.joinRequest ||
            NoticeKind.report ||
            NoticeKind.reportUnanswered:
          expect(
            DemoCommunity.values.map((community) => community.id),
            contains(notice.subjectId),
          );
        case NoticeKind.operatorAnnouncement:
          expect(
            demoAnnouncements().where((a) => a.unread).map((a) => a.id),
            contains(notice.subjectId),
          );
      }
    }
  });

  test('the reports to the operators have every outcome', () async {
    final core = demoCore();
    final reports = (await core.reports().handedIn())!.items;
    expect(reports.map((report) => report.decision?.outcome).toSet(), {
      null,
      ...OperatorOutcome.values,
    });
    final times = [for (final report in reports) report.atMs];
    expect(times, [...times]..sort((a, b) => b.compareTo(a)));
    final cards = {for (final card in demoCards()) card.communityId: card};
    final communities = {
      for (final community in demoCommunities()) community.id: community,
    };
    for (final HandedInReport(:reportId, :subject, :atMs, :decision)
        in reports) {
      expect(reportId, matches(RegExp(r'^r_[A-Za-z0-9_-]{22}$')));
      if (decision != null) expect(decision.atMs, greaterThan(atMs));
      switch (subject) {
        case HandedInSubject_Community(:final communityId, :final serverName):
          expect(
            communities[communityId]?.current.serverName ??
                cards[communityId]?.serverName,
            serverName,
          );
        case HandedInSubject_Chat(:final chatId):
          expect([
            null,
            for (final chat in demoChats()) chat.chatId,
          ], contains(chatId));
      }
    }
  });

  test('its account is on the first of two servers', () async {
    final core = demoCore();
    final server = await core.settings().server().first;
    expect(server!.serverName, DemoPerson.me.server);
    expect(server.announcements.map((a) => a.unread), [true, false]);
    final profile = await core.settings().ownProfile().first;
    expect(profile!.name, DemoPerson.me.nickname);
    expect(await core.auth().loginIdentity(), demoIdentity);
    final other = await core.auth().serverInfo(server: 'community.example');
    expect(other.inviteCodeRequired, isTrue);
  });

  test('the conversations that take up space are among the others', () async {
    final storage = await demoCore().settings().storageUse();
    final chats = demoChats().map((chat) => chat.chatId);
    final sizes = [
      for (final conversation in storage.conversations)
        conversation.picturesBytes + conversation.filesBytes,
    ];
    expect(sizes, [...sizes]..sort((a, b) => b.compareTo(a)));
    for (final conversation in storage.conversations) {
      switch (conversation.kind) {
        case StoredKind.chat:
          expect(chats, contains(conversation.conversationId));
        case StoredKind.channel:
          expect(
            DemoCommunity.values.map((community) => community.title),
            contains(conversation.communityName),
          );
      }
    }
  });

  test('the directory has several pages, and its cards open', () async {
    final core = demoCore();
    final first = await core.directoryApi.search(query: const DirectoryQuery());
    expect(first.nextCursor, isNotNull);
    final keys = demoCategories.map((category) => category.key).toSet();
    for (final card in demoCards()) {
      expect(keys, contains(card.category));
      final preview = await core.communitiesApi.previewCommunity(
        communityId: card.communityId,
      );
      expect(preview.name, card.name);
    }
  });

  test('the links open', () async {
    final core = demoCore();
    expect(
      await core.openLink(
        link: demoUserLink(DemoPerson.ada),
        entry: const LinkEntry.scan(),
      ),
      LinkTarget.user(
        userId: DemoPerson.ada.id,
        serverName: 'community.example',
        askFirst: true,
      ),
    );
    expect(
      await core.openLink(
        link: demoCommunityLink(DemoCommunity.film),
        entry: const LinkEntry.scan(),
      ),
      LinkTarget.community(
        communityId: DemoCommunity.film.id,
        serverName: UsirConstants.officialServerName,
        askFirst: false,
      ),
    );
  });

  test('its times count back from the clock', () {
    final now = DateTime(2026, 7, 1, 14, 30);
    withClock(Clock.fixed(now), () {
      expect(demoTime(Duration.zero), now.millisecondsSinceEpoch);
      expect(
        demoChats().first.lastMessage!.sentAtMs,
        now.subtract(const Duration(minutes: 3)).millisecondsSinceEpoch,
      );
    });
  });
}
