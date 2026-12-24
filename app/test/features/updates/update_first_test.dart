// SPDX-License-Identifier: AGPL-3.0-only

// What the app does by itself about a newer version.

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/me/about_page.dart';
import 'package:usir_app/features/updates/update_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../../support/fake_updates.dart';
import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import '../account/pages.dart';

final _page = find.byType(UpdatePage);

/// The app of somebody who has an account.
MockUsirApp _core() => MockUsirApp(phone: MockPhone.regular());

void main() {
  testWidgets('asks for the update once after every start when the app is too '
      'old', (tester) async {
    final core = _core();
    final updates = FakeUpdates(newerVersion(mandatory: true));
    await startApp(tester, core, updates: updates);
    expect(_page, findsOneWidget);
    // The app has only just asked the website by itself.
    expect(updates.looks, 0);

    // A phone that does not get the update can still be used.
    await tapOn(tester, key('updates.later'));
    expect(_page, findsNothing);
    expect(find.byType(HomeTabs), findsOneWidget);
    expect(key('banner.update'), findsOneWidget);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.about'));
    await goBack(tester);
    expect(_page, findsNothing);

    await startApp(tester, core, updates: updates);
    expect(_page, findsOneWidget);
  });

  testWidgets('waits until nothing else is in front of the first page', (
    tester,
  ) async {
    final updates = FakeUpdates();
    await startApp(tester, _core(), updates: updates);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.about'));
    updates.publish(newerVersion(mandatory: true));
    await settle(tester);
    expect(_page, findsNothing);
    expect(find.byType(AboutPage), findsOneWidget);
    await goBack(tester);
    expect(_page, findsOneWidget);
  });

  testWidgets('asks also before there is an account', (tester) async {
    await startApp(
      tester,
      newPhone(),
      updates: FakeUpdates(newerVersion(mandatory: true)),
    );
    expect(_page, findsOneWidget);
    await tapOn(tester, key('updates.later'));
    expect(find.byType(WelcomePage), findsOneWidget);
  });

  testWidgets('does not ask for one that can wait', (tester) async {
    await startApp(tester, _core(), updates: FakeUpdates(newerVersion()));
    expect(_page, findsNothing);
    await tapOn(tester, key('banner.update'));
    expect(_page, findsOneWidget);
  });
}
