// SPDX-License-Identifier: AGPL-3.0-only

// What the question before blocking somebody says about the communities that
// the user runs.

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_communities.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/messages/chat_info_page.dart';

import '../../support/page_goldens.dart';
import '../communities/communities.dart' show communityIn, memberIn;
import 'pages.dart';

const _page = ChatInfoPage(chatId: 'chat');

/// What the question says when the peer is in a community that the user runs,
/// and when the app does not know whether it is.
final _managed = find.textContaining('对方也在你管理的');
final _perhaps = find.textContaining('要是对方也在你管理的社群里');

/// The one with the peer, [ada], who is an ordinary member.
MemberEntry _ada({bool invited = false}) =>
    memberIn('ada', 'Ada', viewer: CommunityRole.admin, invited: invited);

MockCommunity _community(
  String id,
  String name, {
  CommunityRole role = CommunityRole.admin,
  CommunityState state = const CommunityState.member(),
  List<MemberEntry>? members,
}) => MockCommunity(
  communityIn(state, id: id, name: name, role: role),
  userId: me,
  members: members ?? [memberIn('me', '小雨', role: role), _ada()],
);

/// The user with a private chat with [ada] and these communities.
MockUsirApp _core(
  List<MockCommunity> communities, {
  MockChatsApi? chats,
  MockCommunitiesApi? api,
}) => MockUsirApp(
  phone: MockPhone(
    session: const SessionState(phase: SessionPhase.signedIn, userId: me),
    profile: const OwnProfile(userId: me, name: '小雨'),
  ),
  chats: chats ?? MockChatsApi(chats: [chatWith()]),
  communities: api ?? MockCommunitiesApi(userId: me, communities: communities),
);

/// A community whose members do not come, as in the first moment after the app
/// has started.
class _Silent extends MockCommunity {
  _Silent(super.view) : super(userId: me);

  /// How often the app asked for them.
  int asked = 0;

  @override
  Stream<List<MemberListDiff>> members() {
    asked++;
    return StreamController<List<MemberListDiff>>().stream;
  }
}

/// Communities that cannot be opened.
class _Closed extends MockCommunitiesApi {
  _Closed(List<MockCommunity> communities)
    : super(userId: me, communities: communities);

  @override
  Future<Community> openCommunity({required String communityId}) async =>
      throw MockErrors.notFound;
}

void main() {
  setUpGoldens();

  Future<void> asks(WidgetTester tester, MockUsirApp core) async {
    await pumpPage(tester, core, _page);
    await tapOn(tester, key('info.block'));
    expect(find.text('拉黑Ada？'), findsOneWidget);
  }

  pageGolden(
    'chat_info_block',
    page: () => _page,
    core: () => _core([_community('books', '读书会')]),
    act: (tester) => tapOn(tester, key('info.block')),
  );

  testWidgets('names the one that the peer is in', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await asks(
      tester,
      _core([
        _community('books', '读书会', role: CommunityRole.owner),
        _community('hiking', '周末爬山', members: [memberIn('me', '小雨')]),
      ], chats: chats),
    );
    expect(find.textContaining('对方也在你管理的“读书会”里。'), findsOneWidget);
    expect(_perhaps, findsNothing);
    await tapOn(tester, agree);
    expect(chats.blockedUserIds, {ada});
  });

  testWidgets('counts them when there are more', (tester) async {
    await asks(
      tester,
      _core([_community('books', '读书会'), _community('hiking', '周末爬山')]),
    );
    expect(find.textContaining('对方也在你管理的 2 个社群里。'), findsOneWidget);
  });

  testWidgets('does not name those that somebody else runs', (tester) async {
    await asks(
      tester,
      _core([
        _community('books', '读书会', role: CommunityRole.member),
        _community(
          'hiking',
          '周末爬山',
          state: const CommunityState.left(),
          role: CommunityRole.owner,
        ),
      ]),
    );
    expect(_managed, findsNothing);
    expect(_perhaps, findsNothing);
  });

  testWidgets('does not name one where the peer is only invited', (
    tester,
  ) async {
    final members = [memberIn('me', '小雨'), _ada(invited: true)];
    await asks(tester, _core([_community('books', '读书会', members: members)]));
    expect(_managed, findsNothing);
    expect(_perhaps, findsNothing);
  });

  testWidgets('says "if" of a peer whose account the app does not know', (
    tester,
  ) async {
    MockChatsApi chats() => MockChatsApi(chats: [chatWith(user: null)]);
    await asks(tester, _core([_community('books', '读书会')], chats: chats()));
    expect(_perhaps, findsOneWidget);
    await tapOn(tester, refuse);

    // Whoever runs none need not read it.
    final core = _core([
      _community('books', '读书会', role: CommunityRole.member),
    ], chats: chats());
    await asks(tester, core);
    expect(_perhaps, findsNothing);
  });

  testWidgets('says "if" when the community cannot be opened', (tester) async {
    await asks(
      tester,
      _core(const [], api: _Closed([_community('books', '读书会')])),
    );
    expect(_perhaps, findsOneWidget);
  });

  testWidgets('does not wait for long, and asks once', (tester) async {
    final books = _Silent(
      communityIn(
        const CommunityState.member(),
        id: 'books',
        role: CommunityRole.admin,
      ),
    );
    await pumpPage(tester, _core([books]), _page);
    final question = find.text('拉黑Ada？');
    await tapOn(tester, key('info.block'));
    expect(question, findsNothing);
    await tapOn(tester, key('info.block'));
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(question, findsOneWidget);
    expect(_perhaps, findsOneWidget);
    expect(books.asked, 1);
  });
}
