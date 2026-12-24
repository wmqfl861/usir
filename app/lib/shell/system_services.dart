// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../core_api/generated/api/auth.dart';
import '../core_api/generated/api/error.dart';
import '../features/common/common.dart';
import 'code_camera.dart';
import 'opened_links.dart';
import 'voice.dart';

/// What the pages need from the phone, beyond what Flutter gives and the
/// core library does on its own. WP9 implements it in `lib/platform/`; tests
/// have a stand-in (`FakeSystem` in `test/support/`), and until then the app
/// runs on [NoSystemServices].
///
/// Every function says when this phone does not have the thing, and the
/// page then shows another way: no function here is there on every phone.
abstract interface class SystemServices {
  /// Opens [url], an `http` or `https` address, in the user's browser. False
  /// when nothing on this phone opens it.
  Future<bool> openInBrowser(String url);

  /// Lets the user log in to [service] with the component that this phone
  /// has for it: for Apple on iOS, for Google on Android where there are
  /// Google's services. [nonce] goes into the token as it is. Never fails:
  /// when the component gives neither a token nor says that the user closed
  /// it, that is [NoServiceComponent], whatever the reason, and the page
  /// goes on with [openLoginPage].
  Future<ServiceAnswer> logInToService(
    LoginService service, {
    required String nonce,
  });

  /// Opens [url], the login page of a service, in the user's browser, in the
  /// way that hands the answer to nobody but this app (contracts/formats/
  /// links.md, "回调怎么回到 App"). The answer comes with [openedLinks],
  /// whichever way that is.
  ///
  /// Where the system can tell when the user closes the page, this is done
  /// only then, or after the answer has come; elsewhere it is done as soon
  /// as the page is open, and nobody learns that the user closed it.
  Future<LoginPage> openLoginPage(String url);

  /// The links to this app that the user opened somewhere else, such as in
  /// the browser, each once. What comes before anybody listens is kept,
  /// first of all the link that started the app. The shell listens to it,
  /// once ([OpenedLinks]).
  Stream<String> get openedLinks;

  /// Keeps what the screen shows out of screenshots, recordings and the
  /// list of recent apps, or stops doing so, as far as the system lets an
  /// app do that: iOS only lets it cover the screen while somebody records
  /// or mirrors it, and in the list of recent apps. Done when it is in
  /// effect; never fails. Pages use [SecretScreen] for this, which keeps
  /// count of them.
  Future<void> hideScreen({required bool hide});

  /// Keeps what the app shows out of the list of recent apps, or stops doing
  /// so: the app lock does this for as long as it is on, whether or not a
  /// page asks for [hideScreen], too. It is not about screenshots, but some
  /// older phones have one switch for both, so no page promises that they
  /// are possible. Never fails.
  Future<void> hideInRecentApps({required bool hide});

  /// Keeps the phone from falling asleep while the app is in front, or no
  /// longer does. Never fails. Pages use [KeepScreenOn] for this, which keeps
  /// count of them.
  Future<void> keepScreenOn({required bool on});

  /// Has the user show that this phone is theirs, in the dialog of the
  /// system: with a fingerprint or their face, or with what they type to
  /// unlock the phone, which always is one of the ways. [reason] says what
  /// for, in a few words in the language of the app. Never fails: when the
  /// phone does not show the dialog, that is [OwnerCheck.closed].
  ///
  /// On some phones the dialog takes the app to the background and back,
  /// which is no reason to lock it. The app lock sees to that, so the pages
  /// ask with `confirmOwner` in `app_lock.dart` and not here. One dialog is
  /// open at a time.
  Future<OwnerCheck> confirmOwner({required String reason});

  /// Puts [text], a password or a key that the user wants in their password
  /// manager, on the clipboard in the way that the system has for secrets:
  /// Android does not show it while it is copied, iOS keeps it from the
  /// user's other devices, and it goes away after a while where the system
  /// can see to that. Never fails.
  Future<void> copySecret(String text);

  /// A path in the app's cache where there is no file yet, for the core
  /// library to write one or [pickFile] to put one. The page deletes it
  /// ([deleteFile]) as soon as it is done with it; what is left when the app
  /// starts is deleted then.
  Future<String> newFile();

  /// Deletes the file at [path], from [newFile], if there is one. Never
  /// fails: the next start tries again.
  Future<void> deleteFile(String path);

  /// Lets the user choose any file in the system's dialog and copies it to
  /// [to], from [newFile]. Gives its name; `null` when they closed the
  /// dialog. Fails with a [UsirError], and leaves nothing behind, when the
  /// file has more than [limit] bytes ([SystemErrorCodes.fileTooLarge]),
  /// when there is no room for the copy (`USIR_ARCHIVE_STORAGE_FULL`), and
  /// when it cannot be read ([SystemErrorCodes.fileUnreadable]).
  Future<String?> pickFile({required String to, int? limit});

  /// Lets the user choose one picture in the system's picker, which shows
  /// them all of theirs and gives the app only that one, without asking for
  /// a permission. Gives the bytes of the file as it is; `null` when they
  /// closed the picker. Fails as [pickFile] does when it has more than
  /// [limit] bytes and when it cannot be read. For a picture that the app
  /// works on itself, such as the one of an account.
  Future<Uint8List?> pickPicture({required int limit});

  /// Lets the user choose pictures to send, at most [most], in the picker of
  /// [pickPicture]. Copies each to a file of its own in the app's cache, one
  /// after the other, in a form that the core library can read: JPEG, PNG,
  /// WebP and GIF files as they are, any other, HEIC for example, as an
  /// upright JPEG, and of a live photo the picture without the video. Nothing
  /// is taken out of them: the core library does that when it sends them.
  ///
  /// What is only in cloud storage comes from there first, which can take
  /// some seconds, so the page shows that it waits. The user may leave it
  /// meanwhile; the page then deletes the copies, as it deletes one from
  /// [newFile], and so it does with each that the core library has not taken
  /// over.
  ///
  /// Fails with a [UsirError], and leaves nothing behind, when there is no
  /// room for them (`USIR_ARCHIVE_STORAGE_FULL`). What it cannot read is
  /// only missing ([ChosenPictures.unreadable]).
  Future<ChosenPictures> pickPictures({required int most});

  /// Writes [bytes] to a new file in the app's cache, for the core library
  /// to read, and gives its path. The page deletes it as one from [newFile].
  /// Fails with a [UsirError] when there is no room
  /// (`USIR_ARCHIVE_STORAGE_FULL`) and when it could not be written
  /// ([SystemErrorCodes.fileNotWritten]).
  Future<String> writeFile(Uint8List bytes);

  /// Lets the user choose in the system's dialog where to keep a copy of
  /// the file at [path], as [name] unless they change that. True once all of
  /// it is written and the file is closed; false when they closed the
  /// dialog. Fails with a [UsirError] when there is no room
  /// (`USIR_ARCHIVE_STORAGE_FULL`) and when it could not be written
  /// ([SystemErrorCodes.fileNotWritten]), and then deletes what there is of
  /// it.
  Future<bool> keepFile(String path, {required String name});

  /// Adds a copy of the picture at [path] to the user's photos, as [name]
  /// where the system shows names. iOS, and Android before 10, ask the user
  /// first whether the app may do that.
  ///
  /// False when they do not let it. They can change that in the settings of
  /// the phone ([openAppSettings]), and [keepFile] works without. Fails with
  /// a [UsirError] when it could not be added, and then nothing of it is
  /// there; with [SystemErrorCodes.fileUnreadable] when it is no picture that
  /// the phone knows.
  Future<bool> savePicture(String path, {required String name});

  /// Opens the file at [path], from [newFile], in the app that the user has
  /// for files of its kind, which sees it as [name]: what comes after the last
  /// dot says what kind that is. iOS shows it over this app if it can, and the
  /// user hands it on from there.
  ///
  /// True once that is open. The file is not at [path] any more then: the
  /// other app can read it for as long as it likes, and what is left when the
  /// app starts is deleted then. False when nothing on this phone opens it, and
  /// always for an Android app: the user would install it as if it came from
  /// this one, and it is whoever sent the file that made it. The file is where
  /// it was then, and the page can offer [keepFile] for it.
  ///
  /// Fails with a [UsirError] when the file cannot be read.
  Future<bool> openFile(String path, {required String name});

  /// Turns on the camera on the back of the phone to look for QR codes, for
  /// `CodeScanner`. Asks the user whether the app may use it if they have
  /// not said so yet; the camera says how that went ([CodeCamera.state]).
  /// One is open at a time.
  CodeCamera openCamera();

  /// Whether the app may use the microphone; asks the user if they have not
  /// said so yet. The page asks when the user wants to record, and not
  /// before.
  Future<MicrophoneAccess> askForMicrophone();

  /// Starts to record the user's voice into the file [to], from [newFile]:
  /// one channel of AAC in an MP4 container, about 240 KB a minute. Done when
  /// the microphone listens. One recording goes on at a time. A voice message
  /// that plays is paused.
  ///
  /// The phone ends it when it falls asleep, as it does whenever the app goes
  /// to the background, so the page keeps it awake ([KeepScreenOn]), as well
  /// as for [openVoice].
  ///
  /// Fails with a [UsirError], and leaves nothing behind, when another app
  /// has the microphone ([SystemErrorCodes.microphoneBusy]), when this app
  /// may not use it, and when there is no room
  /// (`USIR_ARCHIVE_STORAGE_FULL`).
  Future<VoiceRecorder> recordVoice({required String to});

  /// Plays [sound], the bytes of a voice message, as soon as it is ready.
  /// One plays at a time: another one is paused, now and whenever this one
  /// goes on.
  VoicePlayer openVoice(Uint8List sound);

  /// Opens the page of the phone's settings where the user lets this app use
  /// the camera or the microphone, or not. False when the phone does not open
  /// it.
  Future<bool> openAppSettings();
}

/// What came of logging in to a service with the component of the phone
/// ([SystemServices.logInToService]).
sealed class ServiceAnswer {
  const ServiceAnswer();
}

/// The user logged in.
final class ServiceToken extends ServiceAnswer {
  const ServiceToken(this.idToken);

  /// The identity token, for the server of the account.
  final String idToken;
}

/// The user closed it.
final class ServiceClosed extends ServiceAnswer {
  const ServiceClosed();
}

/// This phone has no component for the service, or it does not work here: the
/// service's page in the browser is the way ([SystemServices.openLoginPage]).
final class NoServiceComponent extends ServiceAnswer {
  const NoServiceComponent();
}

/// What came of opening the login page of a service
/// ([SystemServices.openLoginPage]).
enum LoginPage {
  /// It is open, or it has brought the answer.
  opened,

  /// The user closed it before there was an answer.
  closed,

  /// Nothing on this phone opens it.
  noBrowser,
}

/// What came of [SystemServices.confirmOwner].
enum OwnerCheck {
  /// They showed it.
  confirmed,

  /// They closed the dialog, or tried too often.
  closed,

  /// There is no screen lock on this phone: whoever has it in their hands
  /// can use it.
  noScreenLock,
}

/// What comes of [SystemServices.pickPictures]: nothing when the user closed
/// the picker.
@immutable
class ChosenPictures {
  const ChosenPictures({
    this.pictures = const [],
    this.unreadable = 0,
    this.tooMany = 0,
  });

  /// The pictures, in the order in which the user chose them.
  final List<ChosenPicture> pictures;

  /// How many more the phone cannot read, for example because they are only
  /// in cloud storage and there is no network, or because it does not know
  /// their format.
  final int unreadable;

  /// How many the user chose beyond the most that the page takes: some older
  /// phones have no picker that stops them there.
  final int tooMany;
}

/// A picture that the user chose to send.
@immutable
class ChosenPicture {
  const ChosenPicture({
    required this.path,
    required this.bytes,
    required this.image,
  });

  /// Its copy in the app's cache.
  final String path;

  /// How large that is.
  final int bytes;

  /// The copy, for showing it. A page decodes it no larger than it shows it
  /// ([ResizeImage]): a photo of 48 megapixels takes 190 MB of memory as it
  /// is.
  final ImageProvider image;
}

/// What the functions about files fail with, besides having no room
/// (`USIR_ARCHIVE_STORAGE_FULL`).
abstract final class SystemErrorCodes {
  /// The file is larger than the page can use.
  static const fileTooLarge = 'USIR_APP_FILE_TOO_LARGE';

  /// The phone cannot read the file, for example because it is only in
  /// cloud storage and there is no network.
  static const fileUnreadable = 'USIR_APP_FILE_UNREADABLE';

  /// The phone could not write the file, though there is room for it: the
  /// memory card is gone, for example, or the cloud storage does not answer.
  static const fileNotWritten = CoreErrorCodes.fileNotWritten;

  /// Another app has the microphone, a call for example.
  static const microphoneBusy = 'USIR_APP_MICROPHONE_BUSY';
}

/// A phone that has none of it.
class NoSystemServices implements SystemServices {
  const NoSystemServices();

  @override
  Future<bool> openInBrowser(String url) async => false;

  @override
  Future<ServiceAnswer> logInToService(
    LoginService service, {
    required String nonce,
  }) async => const NoServiceComponent();

  @override
  Future<LoginPage> openLoginPage(String url) async => LoginPage.noBrowser;

  @override
  Stream<String> get openedLinks => const Stream.empty();

  @override
  Future<void> hideScreen({required bool hide}) async {}

  @override
  Future<void> hideInRecentApps({required bool hide}) async {}

  @override
  Future<void> keepScreenOn({required bool on}) async {}

  @override
  Future<OwnerCheck> confirmOwner({required String reason}) async =>
      OwnerCheck.noScreenLock;

  @override
  Future<void> copySecret(String text) =>
      Clipboard.setData(ClipboardData(text: text));

  static const _noDialogs = UsirError(
    kind: ErrorKind.unsupported,
    code: 'USIR_CLIENT_UNSUPPORTED',
    message: 'this phone has no dialog for files',
  );

  @override
  Future<String> newFile() async => throw _noDialogs;

  @override
  Future<void> deleteFile(String path) async {}

  @override
  Future<String?> pickFile({required String to, int? limit}) async =>
      throw _noDialogs;

  @override
  Future<Uint8List?> pickPicture({required int limit}) async =>
      throw _noDialogs;

  @override
  Future<ChosenPictures> pickPictures({required int most}) async =>
      throw _noDialogs;

  @override
  Future<String> writeFile(Uint8List bytes) async => throw _noDialogs;

  @override
  Future<bool> keepFile(String path, {required String name}) async =>
      throw _noDialogs;

  @override
  Future<bool> savePicture(String path, {required String name}) async =>
      throw _noDialogs;

  @override
  Future<bool> openFile(String path, {required String name}) async => false;

  @override
  CodeCamera openCamera() => const NoCamera();

  @override
  Future<MicrophoneAccess> askForMicrophone() async => MicrophoneAccess.missing;

  @override
  Future<VoiceRecorder> recordVoice({required String to}) async =>
      throw const UsirError(
        kind: ErrorKind.unsupported,
        code: 'USIR_CLIENT_UNSUPPORTED',
        message: 'this phone has no microphone',
      );

  @override
  VoicePlayer openVoice(Uint8List sound) => const NoVoicePlayer();

  @override
  Future<bool> openAppSettings() async => false;
}

/// Hands the services of the phone to the widgets below.
class SystemScope extends InheritedWidget {
  const SystemScope({super.key, required this.system, required super.child});

  /// The services.
  final SystemServices system;

  /// The services of the nearest [SystemScope].
  static SystemServices of(BuildContext context) {
    final scope = context.dependOnInheritedWidgetOfExactType<SystemScope>();
    assert(scope != null, 'no SystemScope above this widget');
    return scope!.system;
  }

  @override
  bool updateShouldNotify(SystemScope oldWidget) =>
      !identical(system, oldWidget.system);
}

/// A page that shows or asks for something that must not leave the phone,
/// such as the 12 words of a key: while it is open, the screen is hidden
/// from screenshots and recordings ([SystemServices.hideScreen]), and the
/// page appears once that is so. It stays hidden while another page is on
/// top.
class SecretScreen extends StatefulWidget {
  const SecretScreen({super.key, required this.child});

  /// The page.
  final Widget child;

  @override
  State<SecretScreen> createState() => _SecretScreenState();
}

class _SecretScreenState extends State<SecretScreen> {
  /// How many are open, as one can lead to the next.
  static int _open = 0;

  /// Hides the screen for all of them.
  static Future<void>? _hiding;

  SystemServices? _system;
  bool _hidden = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_system != null) return;
    final system = _system = SystemScope.of(context);
    if (_open++ == 0) _hiding = system.hideScreen(hide: true);
    _hiding!.then((_) {
      if (mounted) setState(() => _hidden = true);
    });
  }

  @override
  void dispose() {
    if (--_open == 0) _system!.hideScreen(hide: false);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      _hidden ? widget.child : const Scaffold();
}

/// A page where something goes on that a sleeping phone breaks off, such as
/// moving the messages to another phone: the screen stays on for as long as
/// the page is there ([SystemServices.keepScreenOn]).
class KeepScreenOn extends StatefulWidget {
  const KeepScreenOn({super.key, required this.child});

  /// The page.
  final Widget child;

  @override
  State<KeepScreenOn> createState() => _KeepScreenOnState();
}

class _KeepScreenOnState extends State<KeepScreenOn> {
  /// How many there are, as one can take the place of another.
  static int _open = 0;

  SystemServices? _system;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_system != null) return;
    final system = _system = SystemScope.of(context);
    if (_open++ == 0) system.keepScreenOn(on: true);
  }

  @override
  void dispose() {
    if (--_open == 0) _system!.keepScreenOn(on: false);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
