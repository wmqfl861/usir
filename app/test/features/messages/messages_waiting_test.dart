// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/features/messages/messages_waiting.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

void main() {
  testWidgets('counts unread messages and notices', (tester) async {
    final chats = MockChatsApi(
      chats: [
        chatWith(id: 'first', unread: 2),
        chatWith(id: 'second', user: ben),
        chatWith(id: 'muted', user: '@ucleo:usir.test', unread: 5, muted: true),
      ],
    );
    final core = signedIn(chats);
    await pumpPage(
      tester,
      core,
      MessagesWaiting(builder: (context, count) => Text('$count wait')),
    );
    expect(find.text('2 wait'), findsOneWidget);

    chats.updateChat(chatWith(id: 'second', user: ben, unread: 1));
    await settle(tester);
    expect(find.text('3 wait'), findsOneWidget);

    core.noticeList.value = [
      const Notice(
        id: 'report',
        kind: NoticeKind.report,
        subjectId: 'community',
        createdAtMs: 0,
      ),
    ];
    await settle(tester);
    expect(find.text('4 wait'), findsOneWidget);

    // A request that waits for an answer is a notice, too.
    chats.receiveRequest(from: '@udora:usir.test');
    await settle(tester);
    expect(find.text('5 wait'), findsOneWidget);

    chats.updateChat(chatWith(id: 'first'));
    await settle(tester);
    expect(find.text('3 wait'), findsOneWidget);
  });
}
