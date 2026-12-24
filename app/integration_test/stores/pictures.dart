// SPDX-License-Identifier: AGPL-3.0-only

// The app for the pictures of it in the two stores (docs/stores/README.md): its
// own pages, on what StoreContent says, without a server. It shows one after
// the other, in both languages. tests/e2e/wp9/store_pictures.sh takes a picture
// of each: the app writes where it belongs, such as "en/2-chat", into the file
// "shown" in its directory for what can be made again, and goes on when the
// script has removed the file. After the last one it writes "end".

import 'dart:io';
import 'dart:ui' as ui;

import 'package:clock/clock.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/platform/phone_services.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/usir_shell.dart';

import 'content.dart';
import 'view.dart';

/// The pictures, in the order in which a store shows them.
enum StorePicture {
  /// A channel of a community.
  channel,

  /// A private chat.
  chat,

  /// Who can join a new community, and what is encrypted then.
  create,

  /// The public directory.
  directory,

  /// What the user decides about private chats.
  privacy,

  /// The ways to an account, with and without giving anything about oneself.
  welcome;

  /// The app for it on the phone [system], before [open].
  Future<Widget> app(StoreContent content, SystemServices system) async =>
      UsirShell(
        core: this == welcome
            ? content.signedOut()
            : content.signedIn(await _photo()),
        system: system,
        locale: Locale(content.language),
        themeMode: ThemeMode.light,
      );

  /// Goes to its page in [app], as a user does.
  Future<void> open(WidgetController user, StoreContent content) async {
    Future<void> tap(String key) async {
      await user.tap(find.byKey(Key(key)));
      await user.pumpAndSettle();
    }

    await user.pumpAndSettle();
    switch (this) {
      case channel:
        await tap('tab.communities');
        await tap('community.${StoreContent.communityId}');
        await tap('channel.${StoreContent.channelKey}');
      case chat:
        await tap('tab.messages');
        await tap('chat.${StoreContent.chatId}');
      case create:
        await tap('tab.communities');
        await tap('communities.create');
        await user.tap(find.byKey(const Key('create.name')));
        await user.pumpAndSettle();
        user
            .state<EditableTextState>(
              find.descendant(
                of: find.byKey(const Key('create.name')),
                matching: find.byType(EditableText),
              ),
            )
            .userUpdateTextEditingValue(
              TextEditingValue(text: content.communityName),
              SelectionChangedCause.keyboard,
            );
        await user.pumpAndSettle();
        await tap('create.next');
        await tap('create.mode.${JoinMode.approval.name}');
      case directory:
        await tap('tab.communities');
        await tap('communities.search');
      case privacy:
        await tap('tab.me');
        await tap('me.privacy');
      case welcome:
    }
    // Some pages open the keyboard, which would hide half of them.
    FocusManager.instance.primaryFocus?.unfocus();
    await user.pumpAndSettle();
  }

  /// Where the picture of it belongs.
  String file(StoreContent content) => '${content.language}/${index + 1}-$name';
}

/// The picture in the messages, as a PNG file.
Future<Uint8List> _photo() async {
  final recorder = ui.PictureRecorder();
  drawView(Canvas(recorder));
  final picture = await recorder.endRecording().toImage(
    photoSize.width.toInt(),
    photoSize.height.toInt(),
  );
  final file = await picture.toByteData(format: ui.ImageByteFormat.png);
  return file!.buffer.asUint8List();
}

Future<void> main() => withClock(Clock.fixed(storeTime), () async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  WidgetsApp.debugAllowBannerOverride = false;
  useWholeScreen();
  installThrowingCore();
  final shown = File('${(await getTemporaryDirectory()).path}/shown');
  Future<void> say(String text) async {
    // Under its name only when it is complete.
    File('${shown.path}.new')
      ..writeAsStringSync(text)
      ..renameSync(shown.path);
    while (shown.existsSync()) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  }

  for (final content in StoreContent.all) {
    for (final picture in StorePicture.values) {
      final app = await picture.app(content, PhoneServices());
      runApp(KeyedSubtree(key: UniqueKey(), child: app));
      await picture.open(LiveWidgetController(binding), content);
      await say(picture.file(content));
    }
  }
  await say('end');
});
