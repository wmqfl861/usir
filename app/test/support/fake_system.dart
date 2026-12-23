// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/system_services.dart';

/// A phone that has everything, and remembers what the app asked it for.
class FakeSystem implements SystemServices {
  /// [core] is the mock core library on this phone, which keeps the files
  /// that the app reads and writes; without it there are none.
  FakeSystem([MockUsirApp? core]) : files = core?.phone.files ?? {};

  /// Whether anything opens web pages.
  bool hasBrowser = true;

  /// The addresses that were opened in the browser, the latest last.
  final List<String> opened = [];

  /// The login services that the phone has a component for.
  final Set<LoginService> components = {...LoginService.values};

  /// The account that the user logs in with in a component: its email
  /// address, which is a token of the mock core library. Without one they
  /// close the component.
  String? serviceAccount = 'me@example.org';

  /// The login pages that were opened in the browser, the latest last.
  final List<String> loginPages = [];

  /// What comes of the next login page, on a phone that knows when the user
  /// closes it: the page stays open until this is completed.
  Completer<LoginPage>? loginWindow;

  final _links = StreamController<String>();

  /// Whether the screen is hidden from screenshots now.
  bool screenHidden = false;

  /// What hiding the screen waits for, if anything.
  Completer<void>? holdHide;

  /// The last secret that the user copied.
  String? copiedSecret;

  /// The files in the app's cache, by path.
  final Map<String, MockBackup> files;

  /// The files that the user has elsewhere, by name: on a computer for
  /// example.
  final Map<String, MockBackup> kept = {};

  /// How large those of them are that are not small, in bytes.
  final Map<String, int> sizes = {};

  /// What the user does in the next dialog for files: they take the file of
  /// this name among [kept], or close the dialog when there is none. By
  /// default they take the one that they kept last.
  String? choice;

  /// Whether the user closes the dialog instead of keeping a file.
  bool closesDialog = false;

  /// What the next functions about files fail with.
  UsirError? fileError;

  int _newFiles = 0;

  @override
  Future<bool> openInBrowser(String url) async {
    if (hasBrowser) opened.add(url);
    return hasBrowser;
  }

  @override
  Future<ServiceAnswer> logInToService(
    LoginService service, {
    required String nonce,
  }) async {
    if (!components.contains(service)) return const NoServiceComponent();
    final account = serviceAccount;
    return account == null ? const ServiceClosed() : ServiceToken(account);
  }

  @override
  Future<LoginPage> openLoginPage(String url) async {
    if (!hasBrowser) return LoginPage.noBrowser;
    loginPages.add(url);
    return await loginWindow?.future ?? LoginPage.opened;
  }

  @override
  Stream<String> get openedLinks => _links.stream;

  /// The user opens [link] somewhere outside of the app.
  void openLink(String link) => _links.add(link);

  @override
  Future<void> hideScreen({required bool hide}) async {
    await holdHide?.future;
    screenHidden = hide;
  }

  @override
  Future<void> copySecret(String text) async => copiedSecret = text;

  @override
  Future<String> newFile() async => '/cache/${++_newFiles}';

  @override
  Future<void> deleteFile(String path) async => files.remove(path);

  @override
  Future<String?> pickFile({required String to, int? limit}) async {
    _throwFileError();
    final name = choice ?? kept.keys.lastOrNull;
    final file = kept[name];
    if (file == null) return null;
    if (limit != null && (sizes[name] ?? 0) > limit) {
      throw const UsirError(
        kind: ErrorKind.invalidInput,
        code: SystemErrorCodes.fileTooLarge,
        message: 'the file is too large (fake system)',
      );
    }
    files[to] = file;
    return name;
  }

  @override
  Future<bool> keepFile(String path, {required String name}) async {
    _throwFileError();
    if (closesDialog) return false;
    kept[name] = files[path]!;
    return true;
  }

  void _throwFileError() {
    final error = fileError;
    if (error != null) throw error;
  }
}

/// The [FakeSystem] that the app runs on.
FakeSystem systemOf(WidgetTester tester) =>
    tester.widget<SystemScope>(find.byType(SystemScope)).system as FakeSystem;
