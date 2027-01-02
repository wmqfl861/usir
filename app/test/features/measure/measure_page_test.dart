// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/conversation/scroll_test/scroll_test_page.dart';
import 'package:usir_app/features/measure/archive_page.dart';
import 'package:usir_app/features/measure/connection_page.dart';
import 'package:usir_app/features/measure/direct_page.dart';
import 'package:usir_app/features/measure/measure_page.dart';
import 'package:usir_app/features/measure/notices_page.dart';
import 'package:usir_app/features/measure/result_page.dart';
import 'package:usir_app/shell/core_scope.dart';

import '../../support/page_goldens.dart';
import '../messages/pages.dart';
import 'fakes.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'measure_empty',
    page: () => MeasurePage(kit: newKit()),
    opened: false,
  );

  pageGolden(
    'measure',
    page: () {
      final kit = newKit()..startPush = FakePush.new;
      written(kit, '移动-5G-广州', connectionRound(1));
      written(kit, 'Example One-1000000', filledArchive());
      return MeasurePage(kit: kit);
    },
    opened: false,
  );

  pageGolden(
    'measure_result',
    page: () {
      final kit = newKit();
      final results = [for (var n = 1; n <= 10; n++) ...connectionRound(n)];
      return ResultPage(kit: kit, file: written(kit, '移动-5G-广州', results));
    },
  );

  testWidgets('leads to every measurement', (tester) async {
    var asksAboutNotices = false;
    final kit = newKit()
      ..startPush = () {
        asksAboutNotices = true;
        return FakePush();
      };
    final core = MockUsirApp();
    await pumpPage(tester, core, MeasurePage(kit: kit));
    expect(kit.startedIn, const Duration(milliseconds: 640));

    await tapOn(tester, key('measure.connection'));
    expect(find.byType(ConnectionPage), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, key('measure.direct'));
    expect(find.byType(DirectPage), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, key('measure.archive'));
    expect(find.byType(ArchivePage), findsOneWidget);
    await goBack(tester);
    expect(asksAboutNotices, isFalse);
    await tapOn(tester, key('measure.notices'));
    expect(find.byType(NoticesPage), findsOneWidget);
    expect(asksAboutNotices, isTrue);
    await goBack(tester);
    await tapOn(tester, key('measure.scrolling'));
    final scrolling = tester.element(find.byType(ScrollTestPage));
    // Its messages are made up, and so is what belongs to them.
    expect(CoreScope.of(scrolling), isNot(same(core)));
  });

  testWidgets('says where the phone keeps the key', (tester) async {
    await pumpPage(tester, MockUsirApp(), MeasurePage(kit: newKit()));
    await tester.scrollUntilVisible(find.text('密钥放在'), 200);
    expect(find.text('安全硬件里'), findsOneWidget);
  });

  testWidgets('shares and deletes results', (tester) async {
    final phone = FakePhone();
    final kit = newKit(phone: phone);
    final file = written(kit, '电信/宽带:上海', connectionRound(1));
    // What is left there from the last time does not go along.
    File('${kit.cache.path}/shared/old.jsonl')
      ..createSync(recursive: true)
      ..writeAsStringSync('old');
    await pumpPage(tester, MockUsirApp(), MeasurePage(kit: kit));

    await tapOn(tester, key('measure.result.0'));
    await tapOn(tester, key('measure.share'));
    expect(phone.shared, {
      '电信_宽带_上海.jsonl': File(file.path).readAsStringSync(),
    });
    expect(Directory('${kit.cache.path}/shared').listSync(), hasLength(1));

    await tapOn(tester, key('measure.delete'));
    await tapOn(tester, key('dialog.confirm'));
    expect(find.byType(ResultPage), findsNothing);
    expect(key('measure.result.0'), findsNothing);
    expect(kit.log.files(), isEmpty);
  });
}
