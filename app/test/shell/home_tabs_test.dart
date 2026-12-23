// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../support/page_goldens.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'tabs',
    opened: false,
    core: () => demoCore(hasNews: false),
    page: () => const HomeTabs(),
    act: (tester) => tester.tap(find.byKey(const Key('tab.me'))),
  );
}
