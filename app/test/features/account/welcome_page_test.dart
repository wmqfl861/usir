// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_account.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

WelcomePage _page({SessionReason? reason}) =>
    WelcomePage(reason: reason, onLoggedIn: (_) {});

void main() {
  setUpGoldens();

  pageGolden(
    'welcome',
    opened: false,
    core: () => newPhone(servers: demoServers()),
    page: _page,
  );

  pageGolden(
    'welcome_only_log_in',
    opened: false,
    core: () => newPhone(
      servers: [
        MockServer(signUpMethods: const [LoginMethod.email]),
      ],
    ),
    page: () => _page(reason: SessionReason.takeoverEnded),
  );

  pageGolden(
    'welcome_offline',
    opened: false,
    core: () => newPhone()..phone.serverError = MockErrors.offline,
    page: () => _page(reason: SessionReason.accountDeleted),
  );

  testWidgets('offers what the server takes', (tester) async {
    final core = newPhone(
      servers: [
        MockServer(loginMethods: const [LoginMethod.phone]),
      ],
    );
    await startApp(tester, core);
    expect(key('welcome.phone'), findsOneWidget);
    expect(key('welcome.email'), findsNothing);
    expect(key('welcome.announcements'), findsNothing);
  });

  testWidgets('says when the server takes no new accounts', (tester) async {
    await startApp(
      tester,
      newPhone(servers: [MockServer(signUpMethods: const [])]),
    );
    expect(find.textContaining('不接受新账号'), findsOneWidget);
    expect(find.textContaining('没有账号会自动注册'), findsNothing);
    expect(key('welcome.email'), findsOneWidget);
  });

  testWidgets('tries again when the server did not answer', (tester) async {
    final core = newPhone()..phone.serverError = MockErrors.offline;
    await startApp(tester, core);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    expect(key('welcome.email'), findsNothing);

    core.phone.serverError = null;
    await tapOn(tester, key('welcome.retry'));
    expect(key('welcome.email'), findsOneWidget);
  });

  testWidgets('goes on with the server that the user chose', (tester) async {
    final core = newPhone(
      servers: [
        MockServer(),
        MockServer(name: own, loginMethods: const [LoginMethod.email]),
      ],
    );
    await startApp(tester, core);
    await tapOn(tester, key('welcome.server'));
    await tapOn(tester, key('server.own'));
    await typeInto(tester, key('server.name'), own);
    await tapOn(tester, key('server.go'));
    await tapOn(tester, key('server.use'));
    expect(find.text('自建服务器'), findsOneWidget);
    expect(find.text(own), findsOneWidget);
    expect(key('welcome.phone'), findsNothing);

    await askForCode(tester);
    await typeInto(tester, key('code.field'), MockCodeCheck.code);
    expect(core.session.value.userId, endsWith(':$own'));
  });

  testWidgets('shows the announcements of the operator', (tester) async {
    await startApp(tester, newPhone(servers: demoServers()));
    await tapOn(tester, key('welcome.announcements'));
    for (final announcement in demoAnnouncements()) {
      expect(find.text(announcement.title!), findsOneWidget);
      expect(find.text(announcement.body), findsOneWidget);
    }
  });

  testWidgets('leads to the rules, the privacy policy and help', (
    tester,
  ) async {
    final system = FakeSystem();
    await startApp(tester, newPhone(), system: system);
    await tapOn(tester, key('welcome.rules'));
    await tapOn(tester, key('welcome.privacy'));
    await tapOn(tester, key('welcome.help'));
    expect(system.opened, [
      'https://${UsirConstants.websiteDomain}/rules',
      'https://${UsirConstants.websiteDomain}/privacy',
      'https://${UsirConstants.websiteDomain}/help',
    ]);

    // Without a browser the user can type the address elsewhere.
    system.hasBrowser = false;
    await tapOn(tester, key('welcome.rules'));
    expect(
      find.text('https://${UsirConstants.websiteDomain}/rules'),
      findsOneWidget,
    );
  });
}
