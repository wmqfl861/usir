// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/me/own_code_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

import '../../support/page_goldens.dart';
import '../../support/taps.dart';
import 'pages.dart';

/// The text of the QR code on the page, if there is one.
String? _shownCode(WidgetTester tester) {
  final found = find.byType(QrCodeImage);
  return found.evaluate().isEmpty
      ? null
      : tester.widget<QrCodeImage>(found).data;
}

void main() {
  setUpGoldens();

  pageGolden('own_code', core: demoCore, page: () => const OwnCodePage());

  // Whoever has the key could verify as this account.
  pageGolden(
    'own_code_leaked',
    core: () => MockUsirApp(
      phone: MockPhone.keyIdentity()
        ..updateSecurity(alerts: [SecurityAlert.keyLeaked]),
    ),
    page: () => const OwnCodePage(),
  );

  testWidgets('shows the link as a code and copies it', (tester) async {
    final copied = watchClipboard(tester);
    final phone = demoPhone();
    await showOn(tester, phone, const OwnCodePage());
    final code = _shownCode(tester);
    expect(
      code,
      startsWith(
        'https://${UsirConstants.websiteDomain}/u#${DemoPerson.me.id}/',
      ),
    );
    await tapOn(tester, key('code.copy'));
    expect(copied, [code]);
  });

  testWidgets('takes the code away at once, and says why', (tester) async {
    final phone = MockPhone.keyIdentity();
    await showOn(tester, phone, const OwnCodePage());
    expect(_shownCode(tester), isNotNull);

    void show({
      EncryptionState encryption = EncryptionState.ready,
      KeyReplacement replacement = KeyReplacement.none,
      List<SecurityAlert> alerts = const [],
    }) => phone.updateSecurity(
      encryption: encryption,
      keyReplacement: replacement,
      alerts: alerts,
    );

    for (final (change, why) in [
      (() => show(alerts: [SecurityAlert.keyLeaked]), '你的密钥可能被别人拿到了'),
      (() => show(alerts: [SecurityAlert.identityReplaced]), '在别的地方被换过'),
    ]) {
      change();
      await settle(tester);
      expect(_shownCode(tester), isNull, reason: why);
      expect(find.textContaining(why), findsOneWidget);
      // Opening the link verifies nothing, so that it may go on.
      expect(key('code.copy'), findsOneWidget);
    }

    void lacks(EncryptionState encryption) => show(encryption: encryption);
    for (final (change, why) in [
      (() => lacks(EncryptionState.unknown), '还在为这个账号准备加密'),
      (() => lacks(EncryptionState.settingUp), '还在为这个账号准备加密'),
      (() => lacks(EncryptionState.notHeld), '还没有这个账号的加密密钥'),
      (() => show(replacement: KeyReplacement.underWay), '正在更换密钥'),
    ]) {
      change();
      await settle(tester);
      expect(_shownCode(tester), isNull, reason: why);
      expect(find.textContaining(why), findsOneWidget);
      expect(key('code.copy'), findsNothing);
    }
    show(alerts: [SecurityAlert.keyUnreadable]);
    await settle(tester);
    expect(_shownCode(tester), isNull);
    expect(find.textContaining('现在读不出这个账号的密钥'), findsOneWidget);
    expect(key('code.copy'), findsNothing);

    show();
    await settle(tester);
    expect(_shownCode(tester), isNotNull);
  });
}
