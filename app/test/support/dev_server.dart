// SPDX-License-Identifier: AGPL-3.0-only

// The development environment (tools/dev/env.sh up), for the tests that run
// against a real server.

import 'dart:convert';
import 'dart:io';

/// The first of its two servers.
const devServer = 'hs1.usir.test';

/// Where its mail ends up (Mailpit).
const _inbox = 'http://127.0.0.1:8025/api/v1';

/// The code in the mail number [number] to [address], which may still be on
/// its way.
Future<String> codeFromMail(String address, {int number = 1}) async {
  final client = HttpClient();
  try {
    Future<Map<String, Object?>> get(String path) async {
      final request = await client.getUrl(Uri.parse('$_inbox/$path'));
      final answer = await request.close();
      final body = await answer.transform(utf8.decoder).join();
      return jsonDecode(body) as Map<String, Object?>;
    }

    final waiting = Stopwatch()..start();
    while (waiting.elapsed < const Duration(seconds: 60)) {
      final inbox = await get('search?query=to:$address');
      final mails = inbox['messages']! as List<Object?>;
      // The latest comes first.
      if (mails.length >= number) {
        final found = mails[mails.length - number]! as Map<String, Object?>;
        final mail = await get('message/${found['ID']}');
        final code = RegExp(r'\b\d{6}\b')
            .firstMatch(mail['Text']! as String)
            ?.group(0);
        if (code != null) return code;
      }
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
    throw StateError('no code has come');
  } finally {
    client.close(force: true);
  }
}
