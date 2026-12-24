// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_backup.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/code_camera.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/voice.dart';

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

  /// The links for the app that shows now, and those that no app has taken.
  StreamController<String>? _links;
  final _waitingLinks = <String>[];

  /// Whether the screen is hidden from screenshots now.
  bool screenHidden = false;

  /// What hiding the screen waits for, if anything.
  Completer<void>? holdHide;

  /// Whether the app is without its content in the list of recent apps now.
  bool hiddenInRecentApps = false;

  /// Whether the phone is kept from falling asleep now.
  bool screenStaysOn = false;

  /// How the user answers when the app asks whether this phone is theirs;
  /// by default they unlock it.
  OwnerCheck owner = OwnerCheck.confirmed;

  /// What the app said it asks that for, the latest last.
  final List<String> ownerReasons = [];

  /// The dialog for it stays open until this is completed, if there is one.
  Completer<void>? ownerDialog;

  /// The last secret that the user copied.
  String? copiedSecret;

  /// The files in the app's cache, by path.
  final Map<String, MockBackup> files;

  /// The files that the user has elsewhere, by name: on a computer for
  /// example.
  final Map<String, MockBackup> kept = {};

  /// The names of the files that the user has kept and that are none of
  /// those, such as texts, the latest last.
  final List<String> keptTexts = [];

  /// How large those of them are that are not small, in bytes.
  final Map<String, int> sizes = {};

  /// Whether the user lets the app add to their photos.
  bool letsAddPictures = true;

  /// The names of the pictures that the app added to them, the latest last.
  final List<String> savedPictures = [];

  /// Whether the user has an app for every file.
  bool opensFiles = true;

  /// The names of the files that the app opened in another one, the latest
  /// last.
  final List<String> openedFiles = [];

  /// What the user does in the next dialog for files: they take the file of
  /// this name among [kept], or close the dialog when there is none. By
  /// default they take the one that they kept last.
  String? choice;

  /// The file of the picture that the user takes in the next picker for
  /// pictures; without one they close it.
  Uint8List? picture;

  /// The pictures that the user takes in the next picker for several;
  /// without any they close it.
  List<FakePicture> pictures = const [];

  /// The picker for several stays open until this is completed, if there is
  /// one.
  Completer<void>? picker;

  /// What the app has written into its cache, by path.
  final Map<String, Uint8List> written = {};

  /// Whether the user closes the dialog instead of keeping a file.
  bool closesDialog = false;

  /// What the next functions about files fail with.
  UsirError? fileError;

  static const _tooLarge = UsirError(
    kind: ErrorKind.invalidInput,
    code: SystemErrorCodes.fileTooLarge,
    message: 'the file is too large (fake system)',
  );

  int _newFiles = 0;

  CameraState _camera = CameraState.running;

  /// The camera that the app has open, if any.
  FakeCamera? openedCamera;

  /// Whether the user lets the app use the microphone.
  MicrophoneAccess microphone = MicrophoneAccess.allowed;

  /// How often the app asked for it.
  int microphoneAsked = 0;

  /// The microphone starts once this is completed, if there is one.
  Completer<void>? microphoneStart;

  /// What starting to record fails with.
  UsirError? recordError;

  /// The recording that goes on now, if any.
  FakeRecorder? recorder;

  /// The voice message that was opened last, until the app closes it.
  FakeVoicePlayer? player;

  /// Whether the phone needs a moment before it plays one:
  /// [FakeVoicePlayer.state] says so until the test changes that.
  bool playsLater = false;

  /// Whether the phone opens the settings of the app.
  bool hasAppSettings = true;

  /// How often the app opened its settings.
  int appSettingsOpened = 0;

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
  Stream<String> get openedLinks {
    // The app may be shown anew, on the same phone.
    final links = _links = StreamController<String>();
    _waitingLinks.forEach(links.add);
    _waitingLinks.clear();
    return links.stream;
  }

  /// The user opens [link] somewhere outside of the app.
  void openLink(String link) => switch (_links) {
    final links? when links.hasListener => links.add(link),
    _ => _waitingLinks.add(link),
  };

  @override
  Future<void> hideScreen({required bool hide}) async {
    await holdHide?.future;
    screenHidden = hide;
  }

  @override
  Future<void> hideInRecentApps({required bool hide}) async =>
      hiddenInRecentApps = hide;

  @override
  Future<void> keepScreenOn({required bool on}) async => screenStaysOn = on;

  @override
  Future<OwnerCheck> confirmOwner({required String reason}) async {
    ownerReasons.add(reason);
    await ownerDialog?.future;
    return owner;
  }

  @override
  Future<void> copySecret(String text) async => copiedSecret = text;

  @override
  Future<String> newFile() async => '/cache/${++_newFiles}';

  @override
  Future<void> deleteFile(String path) async {
    files.remove(path);
    written.remove(path);
  }

  @override
  Future<Uint8List?> pickPicture({required int limit}) async {
    _throwFileError();
    final file = picture;
    if (file != null && file.length > limit) throw _tooLarge;
    return file;
  }

  @override
  Future<ChosenPictures> pickPictures({required int most}) async {
    await picker?.future;
    _throwFileError();
    final chosen = pictures.take(most);
    return ChosenPictures(
      pictures: [
        for (final picture in chosen)
          if (picture.readable)
            ChosenPicture(
              path: await writeFile(picture.file),
              bytes: picture.bytes ?? picture.file.length,
              image: MemoryImage(picture.file),
            ),
      ],
      unreadable: chosen.where((picture) => !picture.readable).length,
      tooMany: pictures.length - chosen.length,
    );
  }

  @override
  Future<String> writeFile(Uint8List bytes) async {
    _throwFileError();
    final path = await newFile();
    written[path] = bytes;
    return path;
  }

  @override
  Future<String?> pickFile({required String to, int? limit}) async {
    _throwFileError();
    final name = choice ?? kept.keys.lastOrNull;
    final file = kept[name];
    if (file == null) return null;
    if (limit != null && (sizes[name] ?? 0) > limit) throw _tooLarge;
    files[to] = file;
    return name;
  }

  @override
  Future<bool> keepFile(String path, {required String name}) async {
    _throwFileError();
    if (closesDialog) return false;
    switch (files[path]) {
      case final backup?:
        kept[name] = backup;
      case null:
        keptTexts.add(name);
    }
    return true;
  }

  @override
  Future<bool> savePicture(String path, {required String name}) async {
    _throwFileError();
    if (letsAddPictures) savedPictures.add(name);
    return letsAddPictures;
  }

  @override
  Future<bool> openFile(String path, {required String name}) async {
    _throwFileError();
    if (!opensFiles || name.toLowerCase().endsWith('.apk')) return false;
    await deleteFile(path);
    openedFiles.add(name);
    return true;
  }

  /// What becomes of the camera when the app opens it, and of the one that is
  /// open now.
  CameraState get camera => _camera;
  set camera(CameraState state) {
    _camera = state;
    openedCamera?.state.value = state;
  }

  /// The camera sees a QR code with [text]. The app must have the camera on;
  /// nothing happens while the scanner takes a break.
  void showCode(String text) {
    final camera = openedCamera;
    if (camera == null || camera.state.value != CameraState.running) {
      throw StateError('the camera is not on: no page is scanning');
    }
    camera._see(text);
  }

  @override
  CodeCamera openCamera() {
    if (openedCamera != null) throw StateError('the camera is on already');
    return openedCamera = FakeCamera._(this);
  }

  @override
  Future<MicrophoneAccess> askForMicrophone() async {
    microphoneAsked++;
    return microphone;
  }

  @override
  Future<VoiceRecorder> recordVoice({required String to}) async {
    if (recorder != null) throw StateError('the app records already');
    await microphoneStart?.future;
    if (recordError case final error?) throw error;
    _silence();
    written[to] = Uint8List(1);
    return recorder = FakeRecorder._(this, to);
  }

  @override
  VoicePlayer openVoice(Uint8List sound) {
    _silence();
    return player = FakeVoicePlayer._(this, sound);
  }

  /// Pauses what plays.
  void _silence() {
    if (player?.state.value == VoicePlayerState.playing) player!.pause();
  }

  @override
  Future<bool> openAppSettings() async {
    if (hasAppSettings) appSettingsOpened++;
    return hasAppSettings;
  }

  void _throwFileError() {
    final error = fileError;
    if (error != null) throw error;
  }
}

/// A picture that the user of a [FakeSystem] can choose.
class FakePicture {
  const FakePicture(this.file, {this.bytes, this.readable = true});

  /// Its file.
  final Uint8List file;

  /// How large the phone says that it is, if not as large as [file] is.
  final int? bytes;

  /// Whether the phone can read it.
  final bool readable;
}

/// The camera of a [FakeSystem], which sees what [FakeSystem.showCode] shows
/// it.
class FakeCamera implements CodeCamera {
  FakeCamera._(this._system) : state = ValueNotifier(_system.camera);

  final FakeSystem _system;
  final _codes = StreamController<String>.broadcast(sync: true);

  /// Whether the scanner takes a break.
  bool paused = false;

  @override
  final ValueNotifier<CameraState> state;

  @override
  Stream<String> get codes => _codes.stream;

  @override
  Widget get picture => const ColoredBox(color: Color(0xff3b4a5c));

  void _see(String text) {
    if (!paused) _codes.add(text);
  }

  @override
  void pause() => paused = true;

  @override
  void resume() => paused = false;

  @override
  void close() {
    _system.openedCamera = null;
    _codes.close();
    state.dispose();
  }
}

/// The microphone of a [FakeSystem] while it records.
class FakeRecorder implements VoiceRecorder {
  FakeRecorder._(this._system, this.path);

  final FakeSystem _system;

  /// The file that it records into.
  final String path;

  final _loudness = StreamController<int>(sync: true);
  int _heard = 0;

  /// What [stop] fails with.
  UsirError? error;

  /// The user speaks for [time].
  void hear(Duration time, {int Function(int tenth)? loudness}) {
    for (var left = time.inMilliseconds ~/ 100; left > 0; left--) {
      if (_loudness.isClosed) return;
      final tenth = _heard++;
      _loudness.add(loudness?.call(tenth) ?? 60);
    }
  }

  /// The phone ends the recording, because a call comes in for example.
  void breakOff() {
    if (_system.recorder == this) _system.recorder = null;
    _loudness.close();
  }

  @override
  Stream<int> get loudness => _loudness.stream;

  @override
  Future<Duration> stop() async {
    breakOff();
    if (error case final error?) throw error;
    return Duration(milliseconds: _heard * 100);
  }
}

/// The loudspeaker of a [FakeSystem] while it plays a voice message.
class FakeVoicePlayer implements VoicePlayer {
  FakeVoicePlayer._(this._system, this.sound)
    : state = ValueNotifier(
        _system.playsLater
            ? VoicePlayerState.preparing
            : VoicePlayerState.playing,
      );

  final FakeSystem _system;

  /// What it plays.
  final Uint8List sound;

  @override
  final ValueNotifier<VoicePlayerState> state;

  @override
  final ValueNotifier<Duration> position = ValueNotifier(Duration.zero);

  @override
  Duration? length;

  @override
  void play() {
    if (_system.player != this) _system._silence();
    state.value = VoicePlayerState.playing;
  }

  @override
  void pause() => state.value = VoicePlayerState.paused;

  /// It has played all of it.
  void end() => state.value = VoicePlayerState.ended;

  @override
  void close() {
    if (_system.player == this) _system.player = null;
    state.dispose();
    position.dispose();
  }
}

/// The [FakeSystem] that the app runs on.
FakeSystem systemOf(WidgetTester tester) =>
    tester.widget<SystemScope>(find.byType(SystemScope)).system as FakeSystem;
