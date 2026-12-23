// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/me/name_page.dart';
import 'package:usir_app/features/me/profile_page.dart';

import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

void main() {
  setUpGoldens();

  pageGolden('profile', core: demoCore, page: () => const ProfilePage());

  pageGolden(
    'profile_key_identity',
    core: () => MockUsirApp(phone: MockPhone.keyIdentity()),
    page: () => const ProfilePage(),
  );

  pageGolden(
    'name',
    core: demoCore,
    page: () => const NamePage(current: '小满'),
    act: (tester) => typeInto(tester, key('name.field'), '满' * 65),
  );

  testWidgets('changes the name', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const ProfilePage());
    await tapOn(tester, key('profile.name'));
    // Nothing to save yet.
    expect(canTap(tester, key('name.save')), isFalse);
    await typeInto(tester, key('name.field'), '  阿满 ');
    await tapOn(tester, key('name.save'));
    expect(find.byType(NamePage), findsNothing);
    expect(phone.profile.value!.name, '阿满');
    expect(find.text('阿满'), findsWidgets);
  });

  testWidgets('takes the name away', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const ProfilePage());
    await tapOn(tester, key('profile.name'));
    await typeInto(tester, key('name.field'), '   ');
    await tapOn(tester, key('name.save'));
    expect(phone.profile.value!.name, isNull);
    expect(find.text('没有名字'), findsWidgets);
  });

  testWidgets('counts the characters as the core library does', (tester) async {
    final phone = demoPhone();
    await showOn(tester, phone, const NamePage(current: null));
    // One picture on the screen, but seven characters.
    const family = '👨\u200d👩\u200d👧\u200d👦';
    await typeInto(tester, key('name.field'), family * 10);
    expect(find.text('太长了，最多 64 个字。'), findsOneWidget);
    expect(canTap(tester, key('name.save')), isFalse);
    await typeInto(tester, key('name.field'), ' ${'a' * 64} ');
    expect(canTap(tester, key('name.save')), isTrue);
  });

  testWidgets('keeps what was typed when the server does not answer', (
    tester,
  ) async {
    final phone = demoPhone()..serverError = MockErrors.offline;
    await showOn(tester, phone, const ProfilePage());
    await tapOn(tester, key('profile.name'));
    await typeInto(tester, key('name.field'), '阿满');
    await tapOn(tester, key('name.save'));
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(find.text('阿满'), findsOneWidget);

    phone.serverError = null;
    await tapOn(tester, key('name.save'));
    expect(phone.profile.value!.name, '阿满');
  });

  testWidgets('copies the account ID', (tester) async {
    final copied = watchClipboard(tester);
    await showOn(tester, demoPhone(), const ProfilePage());
    await tapOn(tester, key('profile.id'));
    expect(copied, [DemoPerson.me.id]);
  });

  testWidgets('has nothing to change while the account can only be read', (
    tester,
  ) async {
    final phone = MockPhone.regular(phase: SessionPhase.readOnly);
    await showOn(tester, phone, const ProfilePage());
    expect(tester.widget<SectionRow>(key('profile.name')).onTap, isNull);
  });
}
