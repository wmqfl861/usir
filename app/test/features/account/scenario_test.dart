// SPDX-License-Identifier: AGPL-3.0-only

// The scenario of a suspended account on the mock core. The same one runs on
// a real server (integration_test/suspended_test.dart).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/suspension.dart';

void main() {
  testWidgets('somebody reads why their account is suspended', (tester) async {
    const reason = ReportReason.harassment;
    const message = '别再催别人了。\n要申诉就写信给我。';
    const address = 'help@example.org';
    final server = MockServer(
      name: 'usir.test',
      contact: const OperatorContact(email: address),
    );
    final core = MockUsirApp(phone: MockPhone.regular(servers: [server]));
    await tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));
    core.phone.suspend(MockPhone.suspension(reason: reason, message: message));
    await readWhySuspended(
      tester,
      reason: reason,
      message: message,
      address: address,
    );
  });
}
