// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/me/own_server_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _limits = '额度';
const _forNewKeys = '新的密钥身份头几天的额度会少一些。';

void main() {
  setUpGoldens();

  pageGolden('own_server', core: demoCore, page: () => const OwnServerPage());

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
