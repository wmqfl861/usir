// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

/// The camera on the back of the phone, looking for QR codes
/// (`SystemServices.openCamera`). Pages use `CodeScanner`, which opens and
/// closes it.
///
/// Only the texts of the codes leave it. It keeps no pictures, writes none to
/// a file and gives none to anybody else.
///
/// While the app is in the background the phone has the camera back, and
/// [state] goes on from [CameraState.starting] when the app returns.
abstract interface class CodeCamera {
  /// What it is doing.
  ValueListenable<CameraState> get state;

  /// The text of every QR code in the picture, again and again for as long
  /// as the code is there; nothing between [pause] and [resume]. A code that
  /// holds no text is left out.
  Stream<String> get codes;

  /// What the camera sees. It fills the space it gets, and what does not fit
  /// is cut off: a code that the user cannot see is not in [codes] either.
  /// Black while there is no picture. The scanner shows it in one place only.
  Widget get picture;

  /// Stops looking for codes; the picture stands still.
  void pause();

  /// Goes on after [pause].
  void resume();

  /// Turns the camera off, at once. Nothing else is called after it.
  void close();
}

/// What a [CodeCamera] is doing.
enum CameraState {
  /// It is starting; the system may be asking the user whether the app may
  /// use it.
  starting,

  /// Its picture is there.
  running,

  /// The user does not let the app use the camera, and the system does not
  /// ask them again. When the app comes back from the settings, the camera
  /// looks whether that has changed.
  notAllowed,

  /// Another app has it, or it does not work right now. It stays so; the
  /// scanner opens the camera anew when the user asks for it.
  busy,

  /// This phone has none.
  missing,
}

/// The camera of a phone that has none.
class NoCamera implements CodeCamera {
  const NoCamera();

  @override
  ValueListenable<CameraState> get state => const _Missing();

  @override
  Stream<String> get codes => const Stream.empty();

  @override
  Widget get picture => const SizedBox.expand();

  @override
  void pause() {}

  @override
  void resume() {}

  @override
  void close() {}
}

/// A state that never changes.
class _Missing implements ValueListenable<CameraState> {
  const _Missing();

  @override
  CameraState get value => CameraState.missing;

  @override
  void addListener(VoidCallback listener) {}

  @override
  void removeListener(VoidCallback listener) {}
}
