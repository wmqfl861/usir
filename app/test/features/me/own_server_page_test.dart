// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/operator_contact.dart';
import 'package:usir_app/features/me/own_server_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _limits = '额度';
const _forNewKeys = '新的密钥身份头几天的额度会少一些。';

void main() {
  setUpGoldens();

  // All of it, down to the limits.
  pageGolden(
    'own_server',
    size: Size(phone.width, 1160),
    core: demoCore,
    page: () => const OwnServerPage(),
  );

  testWidgets('leaves out what the server has not said', (tester) async {
    final phone = MockPhone(
      session: demoPhone().session.value,
      servers: [
        MockServer(
          name: DemoPerson.me.server,
          retention: const ServerRetention(privateDays: 3),
          limits: const ServerLimits(),
          relay: false,
        ),
      ],
    );
    await showOn(tester, phone, const OwnServerPage());
    expect(find.text('3 天'), findsOneWidget);
    expect(find.text(_limits), findsNothing);
  });

  testWidgets('says how to reach the operator, if they have said it', (
    tester,
  ) async {
    final server = MockServer(name: DemoPerson.me.server);
    final phone = MockPhone(
      session: demoPhone().session.value,
      servers: [server],
    );
    await showOn(tester, phone, const OwnServerPage());
    expect(find.byType(OperatorContactSection), findsNothing);
    server.update(contact: const OperatorContact(email: 'help@example.org'));
    await showOn(tester, phone, const OwnServerPage());
    await tester.scrollUntilVisible(find.text('help@example.org'), 100);
    expect(find.text('怎样找到 ${DemoPerson.me.server} 的运营者'), findsOneWidget);
  });

  testWidgets('says how large a file can be, through the server and through '
      'the relay', (tester) async {
    MockServer server({required bool relay}) => MockServer(
      name: DemoPerson.me.server,
      limits: const ServerLimits(fileBytes: 20 * 1024 * 1024),
      relay: relay,
    );
    Future<void> show(MockServer server) => showOn(
      tester,
      MockPhone(session: demoPhone().session.value, servers: [server]),
      const OwnServerPage(),
    );
    String? most(String title) => tester
        .widgetList<SectionRow>(find.byType(SectionRow))
        .where((row) => row.title == title)
        .firstOrNull
        ?.value;

    await show(server(relay: true));
    await tester.scrollUntilVisible(find.text(_limits), 100);
    expect((most('经服务器发的文件'), most('经中继发的文件')), ('最大 20 MB', '最大 200 MB'));
    await show(server(relay: false));
    await tester.scrollUntilVisible(find.text(_limits), 100);
    expect((most('经服务器发的文件'), most('经中继发的文件')), ('最大 20 MB', null));
  });

  testWidgets('tells a key identity that it may have less at first', (
    tester,
  ) async {
    await showOn(tester, MockPhone.keyIdentity(), const OwnServerPage());
    await tester.scrollUntilVisible(find.text(_forNewKeys), 100);
    await showOn(tester, demoPhone(), const OwnServerPage());
    await tester.scrollUntilVisible(find.text(_limits), 100);
    expect(find.text(_forNewKeys), findsNothing);
  });

  testWidgets('says when it has not reached the server yet', (tester) async {
    await showOn(tester, MockPhone(), const OwnServerPage());
    expect(find.byType(PagePlaceholder), findsOneWidget);
  });
}
