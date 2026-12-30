// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/shell/languages.dart';

import '../../support/in_app.dart';

UsirError _error(
  ErrorKind kind, {
  String code = 'USIR_CLIENT_TEST',
  int? retryAfterMs,
}) => UsirError(
  kind: kind,
  code: code,
  message: 'for developers',
  retryAfterMs: retryAfterMs == null ? null : BigInt.from(retryAfterMs),
);

/// What says more than its kind.
const _codes = [
  CoreErrorCodes.closed,
  CoreErrorCodes.suspended,
  CoreErrorCodes.archiveKeyMissing,
  CoreErrorCodes.archiveUnreadable,
  CoreErrorCodes.archiveTooNew,
  CoreErrorCodes.archiveStorageFull,
  CoreErrorCodes.archiveBusy,
  CoreErrorCodes.fileNotWritten,
  CoreErrorCodes.secretLocked,
  CoreErrorCodes.secretLost,
  CoreErrorCodes.certificateDate,
  CoreErrorCodes.otherServerUnreachable,
];

void main() {
  for (final locale in supportedLocales) {
    testWidgets('every error has a text in $locale', (tester) async {
      final texts = await withAppContext(tester, locale: locale, (context) {
        return {
          for (final kind in ErrorKind.values)
            kind.name: errorText(context, _error(kind)),
          CoreErrorCodes.timeout: errorText(
            context,
            _error(ErrorKind.network, code: CoreErrorCodes.timeout),
          ),
          for (final code in _codes)
            code: errorText(context, _error(ErrorKind.internal, code: code)),
        };
      });
      // Each says something of its own.
      expect(texts.values.toSet(), hasLength(texts.length));
      for (final MapEntry(key: error, value: text) in texts.entries) {
        expect(text, isNotEmpty, reason: error);
        expect(text, isNot(contains('for developers')), reason: error);
      }
      // Only a bug shows its code, for a report.
      expect(
        texts.entries.where((e) => e.value.contains('USIR_')).map((e) => e.key),
        [ErrorKind.internal.name],
      );
    });
  }

  testWidgets('says how long to wait when the server does', (tester) async {
    final (busy, often) = await withAppContext(tester, (context) {
      return (
        errorText(
          context,
          _error(ErrorKind.unavailable, retryAfterMs: 90 * 1000),
        ),
        errorText(
          context,
          _error(ErrorKind.rateLimited, retryAfterMs: 30 * 1000),
        ),
      );
    });
    expect(busy, contains('2 分钟'));
    expect(often, contains('30 秒'));
  });

  test('a wait that is over is none', () {
    Duration? wait(int? ms) =>
        retryAfter(_error(ErrorKind.unavailable, retryAfterMs: ms));
    expect(wait(null), isNull);
    expect(wait(0), isNull);
    expect(wait(-5), isNull);
    expect(wait(1500), const Duration(milliseconds: 1500));
  });

  testWidgets('waits are rounded up, never down', (tester) async {
    final found = await withAppContext(
      tester,
      locale: const Locale('en'),
      (context) => [
        for (final wait in const [
          Duration(milliseconds: 1),
          Duration(seconds: 59, milliseconds: 1),
          Duration(minutes: 1),
          Duration(minutes: 1, milliseconds: 1),
          Duration(minutes: 59, seconds: 1),
          Duration(hours: 1, seconds: 1),
          Duration(hours: 24),
          Duration(days: 2, seconds: 1),
        ])
          waitText(context, wait),
      ],
    );
    expect(found, [
      '1 second',
      '60 seconds',
      '60 seconds',
      '2 minutes',
      '60 minutes',
      '2 hours',
      '24 hours',
      '3 days',
    ]);
  });
}
