// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/features/communities/preview_page.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/person_page.dart';
import 'package:usir_app/features/messages/start_chat_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

/// Links that the mock core knows.
const _links = {
  'link of Ben': LinkTarget.user(
    userId: ben,
    serverName: 'other.test',
    askFirst: true,
  ),
  'link of a community': LinkTarget.community(
    communityId: 'community',
    serverName: 'usir.test',
    askFirst: false,
  ),
};

const _page = StartChatPage();

/// Types [input] and goes on.
Future<void> _next(WidgetTester tester, String input) async {
  await tester.enterText(key('start.input'), input);
  await settle(tester);
  await tapOn(tester, key('start.next'));
}

void main() {
  setUpGoldens();

  pageGolden('start_chat', page: () => _page);

  pageGolden(
    'start_chat_unknown',
    page: () => _page,
    core: () => signedIn(MockChatsApi()),
    act: (tester) => _next(tester, 'somebody'),
  );

  testWidgets('goes on with an account ID', (tester) async {
    await pumpPage(tester, signedIn(MockChatsApi()), _page);
    await _next(tester, ' $ada\n');
    final page = tester.widget<ComposeRequestPage>(
      find.byType(ComposeRequestPage),
    );
    expect(page.userId, ada);
  });

  testWidgets('goes on with a link', (tester) async {
    await pumpPage(tester, signedIn(MockChatsApi(), links: _links), _page);
    await _next(tester, 'link of Ben');
    final page = tester.widget<PersonPage>(find.byType(PersonPage));
    expect(page.link, 'link of Ben');
    expect(page.target, _links['link of Ben']);
  });

  testWidgets('pastes', (tester) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async => call.method == 'Clipboard.getData'
          ? <String, Object?>{'text': '  link of Ben\n'}
          : null,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await pumpPage(tester, signedIn(MockChatsApi(), links: _links), _page);
    await tapOn(tester, key('start.paste'));
    await tapOn(tester, key('start.next'));
    expect(find.byType(PersonPage), findsOneWidget);
  });

  testWidgets('says what is wrong with other input', (tester) async {
    await pumpPage(tester, signedIn(MockChatsApi(), links: _links), _page);
    for (final (input, problem) in [
      ('nobody', '认不出这个链接或账号 ID，请核对一遍。'),
      ('https://example.org/', '认不出这个链接或账号 ID，请核对一遍。'),
      // Only the start of a link of ours.
      ('usir:', '这个链接不完整或者有错，请对方重新复制一次。'),
      (me, '这是你自己的账号。'),
      // The same account, as somebody might type it.
      ('@ume:USIR.Test', '这是你自己的账号。'),
    ]) {
      await _next(tester, input);
      expect(find.text(problem), findsOneWidget, reason: input);
      expect(find.byType(StartChatPage), findsOneWidget);

      // It goes with the next letter.
      await tester.enterText(key('start.input'), '$input!');
      await settle(tester);
      expect(find.text(problem), findsNothing, reason: input);
    }
  });

  testWidgets('opens the link of a community as well', (tester) async {
    await pumpPage(tester, signedIn(MockChatsApi(), links: _links), _page);
    await _next(tester, 'link of a community');
    expect(find.byType(CommunityPreviewPage), findsOneWidget);
  });

  testWidgets('goes on only once there is something', (tester) async {
    await pumpPage(tester, signedIn(MockChatsApi()), _page);
    await tester.enterText(key('start.input'), '  ');
    await settle(tester);
    await tapOn(tester, key('start.next'));
    expect(find.byType(ComposeRequestPage), findsNothing);
    expect(find.text('认不出这个链接或账号 ID，请核对一遍。'), findsNothing);
  });

  test('recognises account IDs', () {
    for (final (input, id) in [
      (ada, ada),
      (' $ada ', ada),
      ('@uada:Usir.TEST', ada),
      ('@u:usir.test:8448', '@u:usir.test:8448'),
      ('@u:[2001:DB8::1]', '@u:[2001:db8::1]'),
      // The name of an account has no capitals; the core library looks at
      // these again, as links.
      ('@Uada:usir.test', null),
      ('uada:usir.test', null),
      ('@uada', null),
      ('@uada:', null),
      ('@u ada:usir.test', null),
      ('$ada $ben', null),
      ('', null),
    ]) {
      expect(accountIdIn(input), id, reason: input);
    }
  });
}
