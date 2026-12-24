// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/community_admin/invite_page.dart';
import 'package:usir_app/features/community_admin/invite_person_page.dart';
import 'package:usir_app/features/scan/code_scanner.dart';

import '../../support/clipboard.dart';
import '../../support/fake_system.dart';
import '../messages/pages.dart' show chatWith, identityOf, wasReset;
import 'people.dart';

/// Codes that the camera may see, and links that somebody may send.
const _noors = 'usir://u#noor';
const _songcis = 'usir://u#songci';
const _mine = 'usir://u#me';
const _communitys = 'usir://c#hiking';
const _broken = 'usir://u#broken';

const _links = {
  _noors: LinkTarget.user(
    userId: noor,
    serverName: 'usir.test',
    askFirst: false,
  ),
  _songcis: LinkTarget.user(
    userId: songci,
    serverName: elsewhere,
    askFirst: true,
  ),
  _mine: LinkTarget.user(userId: me, serverName: 'usir.test', askFirst: false),
  _communitys: LinkTarget.community(
    communityId: hiking,
    serverName: elsewhere,
    askFirst: false,
  ),
};

const _page = InvitePage(communityId: hiking);

/// Counts how often a server is asked who somebody is.
class _Security extends MockSecurityApi {
  _Security(ContactIdentity identity)
    : super(
        contacts: {
          const ContactRef.user(userId: noor): identity,
          const ContactRef.user(userId: songci): identity,
        },
      );

  int asked = 0;

  @override
  Future<ContactIdentity> contactIdentity({
    required ContactRef contact,
    String? link,
  }) {
    asked++;
    return super.contactIdentity(contact: contact, link: link);
  }
}

/// [hiking] with the user as an admin, and what the phone knows about the
/// [identity] of others.
class _Phone {
  _Phone({
    CommunityView? view,
    List<MemberEntry> members = const [],
    ContactIdentity? identity,
    List<ChatSummary> chats = const [],
    SessionPhase phase = SessionPhase.signedIn,
  }) : communities = TestCommunities(
         views: [view ?? managed()],
         members: members,
       ),
       security = _Security(
         identity ?? identityOf(const ContactIdentityState.fine(), user: noor),
       ) {
    core = signedIn(
      communities,
      phase: phase,
      links: {..._links},
      security: security,
      chats: MockChatsApi(chats: chats),
    );
  }

  final TestCommunities communities;
  final _Security security;
  late final MockUsirApp core;

  MockCommunity get community => communities.inside;

  /// The entry of [user] in the member list.
  MemberEntry? entry(String user) =>
      community.memberList.where((member) => member.userId == user).firstOrNull;
}

/// The page that opens first reads the members, and only then asks who the
/// person is, which takes more frames than other pages need.
Future<void> _settle(WidgetTester tester) async {
  await settle(tester);
  await settle(tester);
}

/// The camera of the page sees the code [text], long enough after the last
/// one to take the same again.
Future<void> _scan(WidgetTester tester, String text) async {
  await tester.pump(CodeScanner.rest);
  systemOf(tester).showCode(text);
  await _settle(tester);
}

final _send = key('invite.send');

void main() {
  setUpGoldens();

  pageGolden('invite', page: () => _page, core: () => _Phone().core);

  Widget person(String link) => InvitePersonPage(
    communityId: hiking,
    link: link,
    target: _links[link]! as LinkTarget_User,
  );

  pageGolden(
    'invite_person',
    page: () => person(_noors),
    core: () => _Phone(
      chats: [chatWith(name: 'Noor', user: noor)],
    ).core,
    act: _settle,
  );

  pageGolden(
    'invite_unproven',
    page: () => person(_noors),
    core: () => _Phone(
      identity: identityOf(
        const ContactIdentityState.unproven(),
        user: noor,
        kind: AccountKind.keyIdentity,
      ),
    ).core,
    act: _settle,
  );

  pageGolden(
    'invite_sent',
    page: () => person(_noors),
    core: () => _Phone(
      chats: [chatWith(name: 'Noor', user: noor)],
    ).core,
    act: (tester) async {
      await _settle(tester);
      await tapOn(tester, _send);
    },
  );

  testWidgets('invites whose code the camera sees', (tester) async {
    final phone = _Phone();
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    expect(find.text(noor), findsOneWidget);
    expect(find.textContaining('看得到加入之前的内容'), findsOneWidget);
    expect(phone.community.inviteTasks, isEmpty);

    await tapOn(tester, _send);
    expect(phone.entry(noor)?.invited, isTrue);
    expect(find.text('邀请发出去了，等对方接受。'), findsOneWidget);
    expect(_send, findsNothing);

    // On to the next one, with the camera on again.
    await tapOn(tester, key('invite.next'));
    expect(find.byType(InvitePersonPage), findsNothing);
    await _scan(tester, _songcis);
    expect(find.text(songci), findsOneWidget);
  });

  testWidgets('invites whose link was pasted', (tester) async {
    watchClipboard(tester, text: _noors);
    final phone = _Phone();
    await pumpPage(tester, phone.core, _page);
    await tapOn(tester, key('invite.paste'));
    await _settle(tester);
    await tapOn(tester, _send);
    expect(phone.entry(noor)?.invited, isTrue);
  });

  testWidgets('has nothing to paste', (tester) async {
    watchClipboard(tester);
    await pumpPage(tester, _Phone().core, _page);
    await tapOn(tester, key('invite.paste'));
    expect(find.text('剪贴板里没有文字'), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 10));
  });

  testWidgets('says what else a code is', (tester) async {
    final phone = _Phone();
    phone.core.linkErrors[_broken] = MockLinkErrors.malformed;
    await pumpPage(tester, phone.core, _page);
    for (final (code, title) in [
      (_communitys, '这不是账号的二维码'),
      ('https://example.org/', '这不是账号的二维码'),
      ('WIFI:S:home;;', '这不是账号的二维码'),
      (_broken, '这个二维码不完整'),
    ]) {
      await _scan(tester, code);
      expect(find.text(title), findsOneWidget, reason: code);
      // The camera takes a break while the dialog is open.
      await _scan(tester, _noors);
      expect(find.byType(InvitePersonPage), findsNothing);
      await tapOn(tester, key('dialog.ok'));
    }
    expect(find.byType(InvitePage), findsOneWidget);
  });

  testWidgets('says what else a link is', (tester) async {
    watchClipboard(tester, text: _communitys);
    await pumpPage(tester, _Phone().core, _page);
    await tapOn(tester, key('invite.paste'));
    expect(find.text('这不是账号的链接'), findsOneWidget);
  });

  testWidgets('has nobody to invite who is in already', (tester) async {
    final phone = _Phone(
      members: [
        memberIn('me', 'Me', role: CommunityRole.admin),
        memberIn('noor', 'Noor', viewer: CommunityRole.admin),
      ],
    );
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    expect(find.text('对方已经在这个社群里了。'), findsOneWidget);
    expect(_send, findsNothing);
    // Nobody has to know that the user looked.
    expect(phone.security.asked, 0);

    await goBack(tester);
    await _scan(tester, _mine);
    expect(find.text('这是你自己的账号。'), findsOneWidget);
    expect(_send, findsNothing);
    expect(phone.security.asked, 0);
  });

  testWidgets('sends again what an invitation still misses', (tester) async {
    final phone = _Phone();
    phone.community.stopInvitesAt = ('general', offline);
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    await tapOn(tester, _send);
    expect(find.text('社群的邀请发出去了，有的频道还没有'), findsOneWidget);
    expect(find.textContaining('不用你做什么'), findsOneWidget);

    // Somebody who does not want to wait can send the rest.
    phone.community.stopInvitesAt = null;
    await goBack(tester);
    await _scan(tester, _noors);
    expect(find.textContaining('已经邀请过，对方还没有接受'), findsOneWidget);
    expect(find.text('再发一次邀请'), findsOneWidget);
    await tapOn(tester, _send);
    expect(find.text('邀请发出去了，等对方接受。'), findsOneWidget);
    expect(phone.community.inviteTasks, hasLength(2));
  });

  testWidgets('stops and goes on', (tester) async {
    final phone = _Phone();
    phone.community.holdInvites = true;
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    await tapOn(tester, _send);
    await tapOn(tester, key('invite.stop'));
    expect(phone.entry(noor), isNull);
    expect(_send, findsOneWidget);

    await tapOn(tester, _send);
    await send(tester, phone.community.inviteTasks.last, 3);
    await tapOn(tester, key('invite.stop'));
    expect(phone.entry(noor)?.invited, isTrue);
    expect(find.textContaining('停下来了'), findsOneWidget);

    await tapOn(tester, key('invite.rest'));
    phone.community.inviteTasks.last.sendAll();
    await settle(tester);
    expect(find.text('邀请发出去了，等对方接受。'), findsOneWidget);
  });

  testWidgets('shows on the page of the same person how far it is', (
    tester,
  ) async {
    final phone = _Phone();
    phone.community.holdInvites = true;
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    await tapOn(tester, _send);
    await send(tester, phone.community.inviteTasks.last, 2);
    await goBack(tester);
    await _scan(tester, _noors);
    expect(find.text('2 / 5'), findsOneWidget);
    expect(_send, findsNothing);
  });

  testWidgets('says that somebody is banned', (tester) async {
    final phone = _Phone(
      members: [memberIn('noor', 'Noor', viewer: CommunityRole.admin)],
    );
    await phone.community.ban(userId: noor);
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    await tapOn(tester, _send);
    expect(find.textContaining('对方被这个社群拉黑了'), findsOneWidget);
    expect(keyStarting('invite.'), findsNothing);
  });

  testWidgets('says that the two servers do not deal with each other', (
    tester,
  ) async {
    final phone = _Phone();
    phone.community.approvalError = MockCommunityErrors.blocked(
      CommunityBlock.serverHere,
    );
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    await tapOn(tester, _send);
    // It is the server of the account, and not the one of the community.
    expect(find.text('你的服务器不和这个账号的服务器来往，邀请不了。'), findsOneWidget);
    expect(keyStarting('invite.'), findsNothing);
  });

  testWidgets('says that the community is full', (tester) async {
    final phone = _Phone();
    phone.community.approvalError = full;
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    await tapOn(tester, _send);
    expect(find.textContaining('5,000'), findsOneWidget);
    phone.community.approvalError = null;
    await tapOn(tester, key('invite.retry'));
    expect(phone.entry(noor)?.invited, isTrue);
  });

  testWidgets('asks no other server before the user agrees', (tester) async {
    final phone = _Phone();
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _songcis);
    expect(phone.security.asked, 0);
    expect(_send, findsNothing);
    await tapOn(tester, key('person.goOn'));
    expect(phone.security.asked, 1);
    await tapOn(tester, _send);
    expect(phone.entry(songci)?.invited, isTrue);
  });

  testWidgets('invites nobody whose identity does not hold', (tester) async {
    for (final (state, kind, remark) in [
      (
        const ContactIdentityState.unproven(),
        AccountKind.keyIdentity,
        'contact.unproven',
      ),
      (
        const ContactIdentityState.warning(reason: WarningReason.notRight),
        AccountKind.keyIdentity,
        'contact.notRight',
      ),
      (wasReset, AccountKind.regular, 'contact.reset'),
      (
        const ContactIdentityState.notSetUp(),
        AccountKind.regular,
        'contact.notSetUp',
      ),
    ]) {
      final phone = _Phone(
        identity: identityOf(state, user: noor, kind: kind),
      );
      await pumpPage(tester, phone.core, _page);
      await _scan(tester, _noors);
      expect(key(remark), findsOneWidget, reason: remark);
      expect(_send, findsNothing, reason: remark);
    }
  });

  testWidgets('invites who proved in person who they are', (tester) async {
    final phone = _Phone(
      identity: identityOf(
        const ContactIdentityState.unproven(),
        user: noor,
        kind: AccountKind.keyIdentity,
      ),
    );
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    expect(find.textContaining('才能和对方私聊，或者邀请对方进社群'), findsOneWidget);
    await tapOn(tester, key('contact.verify'));
    await _scan(tester, _noors);
    await tapOn(tester, key('verify.done'));
    await _settle(tester);
    await tapOn(tester, _send);
    expect(phone.entry(noor)?.invited, isTrue);
  });

  testWidgets('invites nobody whose link names another identity', (
    tester,
  ) async {
    final phone = _Phone();
    phone.security.mismatchedLinks.add(_noors);
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    expect(find.text('链接和服务器说的不一样'), findsOneWidget);
    expect(_send, findsNothing);
  });

  testWidgets('needs no identity where everybody may read', (tester) async {
    final phone = _Phone(
      view: managed(joinMode: JoinMode.open),
      identity: identityOf(const ContactIdentityState.notSetUp(), user: noor),
    );
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _songcis);
    expect(phone.security.asked, 0);
    expect(find.textContaining('谁都能加入这个社群'), findsOneWidget);
    await tapOn(tester, _send);
    expect(phone.entry(songci)?.invited, isTrue);
  });

  testWidgets('says that new members do not see what was there before', (
    tester,
  ) async {
    final phone = _Phone(view: managed(historyVisible: false));
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    expect(find.textContaining('加入之前的聊天消息，对方看不到'), findsOneWidget);
  });

  testWidgets('is for the owner and admins', (tester) async {
    final phone = _Phone();
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    phone.community.current = managed(role: CommunityRole.member);
    await settle(tester);
    expect(find.text('只有群主和管理员能邀请。'), findsOneWidget);
    expect(_send, findsNothing);
    await goBack(tester);
    expect(find.text('只有群主和管理员能邀请。'), findsOneWidget);
    expect(key('invite.paste'), findsNothing);
  });

  testWidgets('invites nobody from a phone that can only read', (tester) async {
    final phone = _Phone(phase: SessionPhase.readOnly);
    await pumpPage(tester, phone.core, _page);
    await _scan(tester, _noors);
    expect(canTap(tester, _send), isFalse);
  });
}
