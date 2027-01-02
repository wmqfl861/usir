// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_account.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/features/account/server_page.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/common/common.dart';

import '../../support/clipboard.dart';
import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

void main() {
  setUpGoldens();

  pageGolden('server', page: () => const ServerPage(current: official));

  pageGolden(
    'own_server',
    page: () => OwnServerPage(server: demoServers().last.info.value),
  );

  pageGolden(
    'server_not_found',
    page: () => const ServerPage(current: own),
    act: (tester) => tapOn(tester, key('server.go')),
  );

  group('a self-hosted server', () {
    Future<void> open(WidgetTester tester, List<MockServer> servers) async {
      await startApp(tester, newPhone(servers: [MockServer(), ...servers]));
      await tapOn(tester, key('welcome.server'));
      expect(key('server.name'), findsNothing);
      await tapOn(tester, key('server.own'));
      expect(canTap(tester, key('server.go')), isFalse);
    }

    Future<void> lookUp(WidgetTester tester, String name) async {
      await typeInto(tester, key('server.name'), name);
      await tapOn(tester, key('server.go'));
    }

    testWidgets('is shown before the user chooses it', (tester) async {
      await open(tester, [
        MockServer(name: own, inviteCodes: {'one'}, relay: false),
      ]);
      // As people type and paste: what the core library makes of it counts.
      await lookUp(tester, ' Chat.Example.org ');
      expect(find.text(own), findsOneWidget);
      expect(find.text('要邀请码'), findsOneWidget);
      expect(find.text('不能用，没有中继'), findsOneWidget);
      expect(find.byType(WelcomePage), findsNothing);
      await tapOn(tester, key('server.use'));
      expect(find.byType(WelcomePage), findsOneWidget);
      expect(find.text(own), findsOneWidget);
    });

    testWidgets('says how to reach its operator', (tester) async {
      final server = MockServer(name: own, contact: MockServer.noContact);
      await open(tester, [server]);
      await lookUp(tester, own);
      final title = find.text('怎样找到 $own 的运营者');
      // Nothing about it, as the operator has said nothing.
      expect(find.byType(OwnServerPage), findsOneWidget);
      expect(title, findsNothing);
      await goBack(tester);

      server.update(contact: ownContact);
      await lookUp(tester, own);
      expect(title, findsOneWidget);
      expect(find.textContaining('App 没有核实过'), findsOneWidget);
      // A tap copies it, and opens nothing.
      final copied = watchClipboard(tester);
      await tapOn(tester, find.text('help@example.org'));
      await tapOn(tester, find.text('https://example.org/help'));
      expect(copied, ['help@example.org', 'https://example.org/help']);
      expect(systemOf(tester).opened, isEmpty);
    });

    testWidgets('can be looked at and not chosen', (tester) async {
      await open(tester, [MockServer(name: own)]);
      await lookUp(tester, own);
      await goBack(tester);
      expect(find.byType(ServerPage), findsOneWidget);
      await lookUp(tester, 'chat.example.net');
      expect(find.textContaining('连不上 chat.example.net'), findsOneWidget);
      // The message was about the name before the change.
      await typeInto(tester, key('server.name'), 'chat.example.ne');
      expect(find.textContaining('连不上'), findsNothing);
    });

    testWidgets('that cannot be used says why', (tester) async {
      final server = MockServer(name: own);
      await open(tester, [server]);
      await lookUp(tester, 'https://chat.example.org/');
      expect(find.textContaining('这不是服务器名称'), findsOneWidget);
      server.error = MockLoginErrors.serverUnsupported;
      await lookUp(tester, own);
      expect(find.textContaining('不是 U社 的服务器'), findsOneWidget);
      server.error = MockLoginErrors.serverMismatch;
      await lookUp(tester, own);
      expect(find.textContaining('自报的名称不是这个'), findsOneWidget);
      // The date of the phone is far off.
      server.error = const UsirError(
        kind: ErrorKind.network,
        code: CoreErrorCodes.certificateDate,
        message: 'for developers',
      );
      await lookUp(tester, own);
      expect(find.textContaining('手机的日期和时间对不对'), findsOneWidget);
    });

    testWidgets('can be left for the official one', (tester) async {
      await open(tester, []);
      await lookUp(tester, own);
      await tapOn(tester, key('server.official'));
      expect(find.textContaining('连不上'), findsNothing);
      await tapOn(tester, key('server.go'));
      expect(find.byType(WelcomePage), findsOneWidget);
      expect(find.text(official), findsOneWidget);
    });
  });
}
