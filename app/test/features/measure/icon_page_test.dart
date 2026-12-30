// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/measure/icon_page.dart';
import 'package:usir_app/features/measure/measure_kit.dart';

import '../../support/page_goldens.dart';
import '../messages/pages.dart';
import 'fakes.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'icon',
    page: () => IconPage(
      kit: newKit()..settings = const MeasureSettings(icon: IconShows.dot),
    ),
  );

  testWidgets('remembers what the tester has seen', (tester) async {
    final phone = FakePhone();
    final kit = newKit(phone: phone);
    await pumpPage(tester, MockUsirApp(), IconPage(kit: kit));
    await tapOn(tester, key('measure.icon.show'));
    expect(phone.numbers, [3]);
    expect(kit.settings.icon, isNull);
    await tapOn(tester, key('measure.icon.other'));
    expect(kit.settings.icon, IconShows.other);
    // Nobody has written: it does not stay.
    expect(phone.numbers, [3, 0]);

    // A second look counts.
    await tapOn(tester, key('measure.icon.show'));
    await tapOn(tester, key('measure.icon.number'));
    expect(kit.settings.icon, IconShows.number);
    expect(phone.numbers, [3, 0, 3, 0]);
  });

  testWidgets('says why there is nothing to see', (tester) async {
    final phone = FakePhone()..allowsNotices = false;
    await pumpPage(tester, MockUsirApp(), IconPage(kit: newKit(phone: phone)));
    expect(find.textContaining('没有允许'), findsNothing);
    await tapOn(tester, key('measure.icon.show'));
    expect(find.textContaining('没有允许'), findsOneWidget);
    phone.allowsNotices = true;
    await tapOn(tester, key('measure.icon.show'));
    expect(find.textContaining('没有允许'), findsNothing);
    expect(phone.numbers, [3]);
  });
}
