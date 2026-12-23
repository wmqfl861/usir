// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/features/communities/communities_page.dart';

import '../../support/page_goldens.dart';

void main() {
  setUpGoldens();

  pageGolden(
    'communities_empty',
    opened: false,
    page: () => const CommunitiesPage(),
  );
}
