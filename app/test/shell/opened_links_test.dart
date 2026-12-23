// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/messages/person_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../features/account/pages.dart';
import '../support/fake_system.dart';
import '../support/page_goldens.dart';
import '../support/taps.dart';

/// The user opens [link] in another app.
Future<void> _openLink(WidgetTester tester, String link) async {
  systemOf(tester).openLink(link);
  await settle(tester);
}

void main() {
  setUpAll(installThrowingCore);

  final link = demoUserLink(DemoPerson.values[1]);

  testWidgets('opens the person on top of the current page', (tester) async {
    await startApp(tester, demoCore(hasNews: false));
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.language'));

    await _openLink(tester, link);
    final page = tester.widget<PersonPage>(find.byType(PersonPage));
    expect(page.link, link);
    await goBack(tester);
    expect(find.text('跟随手机'), findsWidgets);

    // Once each.
    await goBack(tester);
    expect(find.byType(PersonPage), findsNothing);
    await _openLink(tester, link);
    expect(find.byType(PersonPage), findsOneWidget);
  });

  testWidgets('says why a link leads nowhere', (tester) async {
    final core = demoCore(hasNews: false);
    const migration = 'usir://m#1';
    const answer = 'usir://oidc#state=old';
    core.links
      ..[migration] = const LinkTarget.migration(deviceId: 'ABCDEFGH23456723')
      ..[answer] = const LinkTarget.loginCallback();
    await startApp(tester, core);

    await _openLink(tester, 'usir://u#broken');
    expect(find.text('这个链接不完整'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));

    // Somebody may want the user to send everything to their phone.
    await _openLink(tester, migration);
    expect(find.textContaining('要用旧手机来扫'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));

    // The answer to a login that is over.
    await _openLink(tester, answer);
    expect(find.byType(AlertDialog), findsNothing);
  });

  testWidgets('waits for the account', (tester) async {
    final core = MockUsirApp(links: demoCore().links);
    await startApp(tester, core);
    expect(key('welcome.link'), findsNothing);
    await _openLink(tester, link);
    expect(find.byType(WelcomePage), findsOneWidget);
    expect(find.text('登录或注册以后，会接着打开你刚才点的链接。'), findsOneWidget);

    core.session.value = SessionState(
      phase: SessionPhase.signedIn,
      userId: DemoPerson.me.id,
    );
    await settle(tester);
    expect(find.byType(PersonPage), findsOneWidget);
    await goBack(tester);
    expect(find.byType(HomeTabs), findsOneWidget);
  });
}
