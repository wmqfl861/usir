// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/features/messages/blocked_page.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/start_chat_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _page = ComposeRequestPage(
  target: ChatTarget.user(userId: ada),
  userId: ada,
);

/// To a member of a community, whose account the member list does not show.
final _toMember = ComposeRequestPage(
  target: ChatTarget.member(
    communityId: DemoCommunity.hiking.id,
    memberId: demoHandle(DemoPerson.yuan),
  ),
  name: DemoPerson.yuan.nickname,
);

/// Writes [note] and sends the request.
Future<void> _send(WidgetTester tester, [String note = '']) async {
  await typeInto(tester, key('compose.note'), note);
  await tapOn(tester, key('compose.send'));
}

void main() {
  setUpGoldens();

  pageGolden('compose', page: () => _page);

  pageGolden('compose_member', page: () => _toMember, core: demoCore);

  pageGolden(
    'compose_too_long',
    page: () => _page,
    act: (tester) => typeInto(tester, key('compose.note'), 'usir ' * 101),
  );

  pageGolden(
    'compose_consent',
    page: () => _page,
    core: () => signedIn(MockChatsApi(neverServerByDefault: true)),
    act: (tester) => _send(tester, 'Hi'),
  );

  pageGolden(
    'compose_blocked',
    page: () => _page,
    core: () =>
        signedIn(MockChatsApi(peerErrors: {ada: MockChatErrors.peerBlocked})),
    act: _send,
  );

  pageGolden(
    'compose_read_only',
    page: () => _page,
    core: () => signedIn(MockChatsApi(), phase: SessionPhase.readOnly),
  );

  testWidgets('sends the note and opens the chat', (tester) async {
    final chats = MockChatsApi();
    await pumpPage(tester, signedIn(chats), _page);
    await _send(tester, '  Hi Ada\n');
    final chat = chats.chats.single;
    expect(chat.state, ChatState.requested);
    expect(chat.request!.note, 'Hi Ada');
    expect(find.byType(PrivateChatPage), findsOneWidget);
    expect(find.textContaining('请求已发出'), findsOneWidget);

    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('the note may be left out', (tester) async {
    final chats = MockChatsApi(neverServerByDefault: true);
    await pumpPage(tester, signedIn(chats), _page);
    await _send(tester, ' \n ');
    // Without a note nothing goes through the servers that needs a consent.
    expect(chats.chats.single.request!.note, isNull);
  });

  testWidgets('lets an account without a name choose one before it asks', (
    tester,
  ) async {
    final chats = MockChatsApi();
    await pumpPage(tester, signedIn(chats, ownName: null), _page);
    await typeInto(tester, key('compose.note'), 'Hi Ada');
    expect(find.textContaining('只看得到你的账号 ID'), findsOneWidget);
    await tapOn(tester, key('nameless.choose'));
    await typeInto(tester, key('name.field'), '小雨');
    await tapOn(tester, key('name.save'));
    expect(key('nameless'), findsNothing);
    await tapOn(tester, key('compose.send'));
    expect(chats.chats.single.request!.note, 'Hi Ada');

    final readOnly = signedIn(
      MockChatsApi(),
      phase: SessionPhase.readOnly,
      ownName: null,
    );
    await pumpPage(tester, readOnly, _page);
    expect(canTap(tester, key('nameless.choose')), isFalse);
  });

  testWidgets('from the page that asks whom, the chat opens above the tabs', (
    tester,
  ) async {
    final chats = MockChatsApi();
    await pumpPage(tester, signedIn(chats), const StartChatPage());
    await tester.enterText(key('start.input'), ada);
    await settle(tester);
    await tapOn(tester, key('start.next'));
    await _send(tester);
    expect(find.byType(PrivateChatPage), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('with "never through the server" on, asks before the note goes', (
    tester,
  ) async {
    final chats = MockChatsApi(neverServerByDefault: true);
    await pumpPage(tester, signedIn(chats), _page);
    await _send(tester, 'Hi');
    expect(find.text('附言要经服务器转交'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(chats.chats, isEmpty);
    expect(find.text('Hi'), findsOneWidget);

    await tapOn(tester, key('compose.send'));
    await tapOn(tester, agree);
    expect(chats.chats.single.request!.note, 'Hi');
    expect(find.byType(PrivateChatPage), findsOneWidget);
  });

  testWidgets('counts characters as the core library does', (tester) async {
    final chats = MockChatsApi();
    await pumpPage(tester, signedIn(chats), _page);
    // Each of these is two UTF-16 units.
    await _send(tester, '𠮷' * 501);
    expect(find.text('最多 500 个字，现在多了 1 个。'), findsOneWidget);
    expect(chats.chats, isEmpty);
    await _send(tester, '𠮷' * 500);
    expect(chats.chats, hasLength(1));
  });

  testWidgets('an existing chat opens, without a new request', (tester) async {
    final chats = MockChatsApi(chats: [chatWith()]);
    await pumpPage(tester, signedIn(chats), _page);
    await _send(tester);
    expect(chats.chats, hasLength(1));
    expect(find.text('你们已经有一段私聊，没有再发请求。'), findsOneWidget);
    expect(find.byType(PrivateChatPage), findsOneWidget);
  });

  testWidgets('says why a request did not go', (tester) async {
    final chats = MockChatsApi();
    await pumpPage(tester, signedIn(chats), _page);
    for (final (error, text) in [
      (
        MockChatErrors.peerUnavailable,
        '找不到这个账号，或者对方还没有设好加密。请核对账号 ID，或者请对方打开一次 App。',
      ),
      (
        MockChatErrors.identityUnconfirmed,
        '要先确认对方是本人：对方的身份对不上，或者你们的私聊是从服务器恢复的。请打开和对方的私聊确认。什么都没有发出去。',
      ),
      (MockChatErrors.identityUpdating, '对方正在更换身份密钥，一般几秒钟就好。请 60 秒后再试。'),
      (
        MockChatErrors.identityRefused,
        '没有核对出对方的身份：服务器拿不出证明，或者有人在冒充。对方删除了账号，也会这样。请当面扫对方手机上的二维码，核对之后才能私聊。',
      ),
      (MockChatErrors.requestLimitExceeded, '今天发出的私聊请求已经到了上限，请 24 小时后再试。'),
      // Without the time that the server gives.
      (
        const UsirError(
          kind: ErrorKind.rateLimited,
          code: 'USIR_DM_REQUEST_LIMIT_EXCEEDED',
          message: 'too many',
        ),
        '今天发出的私聊请求已经到了上限，请 24 小时后再试。',
      ),
      (
        const UsirError(
          kind: ErrorKind.forbidden,
          code: 'USIR_GOVERNANCE_SERVER_BLOCKED',
          message: 'the servers do not deal with each other',
        ),
        '你的服务器不和对方的服务器来往，所以不能和对方私聊。',
      ),
      (MockChatErrors.peerBlocked, '你拉黑了对方，先取消拉黑才能私聊。'),
    ]) {
      chats.peerErrors[ada] = error;
      await tapOn(tester, key('compose.send'));
      expect(find.text(text), findsOneWidget, reason: error.code);
      expect(chats.chats, isEmpty);
    }

    // The block list is one tap away.
    await tapOn(tester, key('compose.blocked'));
    expect(find.byType(BlockedPage), findsOneWidget);
  });
}
