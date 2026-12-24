// SPDX-License-Identifier: AGPL-3.0-only

// An app that does nothing but look for a key identity, for
// tests/e2e/wp9/ios_storage.sh: it opens the core library as the app does, and
// makes a key identity when none is on this phone. It needs no server for that,
// and nobody registers the key. It writes what it has found into the file
// storage.txt in the app's directory for temporary files.

import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/main.dart' show openCore;

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  runApp(const ColoredBox(color: Color(0xFF2E7D32)));
  final found = File('${Directory.systemTemp.path}/storage.txt');
  try {
    final auth = (await openCore()).auth();
    final here = await auth.unregisteredKeyIdentity();
    final key =
        here ??
        await auth.createKeyIdentity(
          server: 'usir.test',
          language: MnemonicLanguage.english,
        );
    found.writeAsStringSync(
      '${here == null ? 'new' : 'old'} ${key.userId()}\n',
    );
  } on Object catch (error) {
    found.writeAsStringSync('error $error\n');
  }
}
