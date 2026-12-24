// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../shell/code_camera.dart';

/// The camera of this phone. The native halves are CameraChannel.kt and
/// CameraChannel.swift: the camera is on while something here listens to
/// them.
class PhoneCamera implements CodeCamera {
  /// Turns it on.
  PhoneCamera() {
    _lifecycle = AppLifecycleListener(onHide: _turnOff, onShow: _turnOn);
    _turnOn();
  }

  static const _system = MethodChannel('org.usir.app/camera');
  static const _events = EventChannel('org.usir.app/camera/events');

  final _state = ValueNotifier(CameraState.starting);
  final _codes = StreamController<String>();
  final _seen = ValueNotifier<_Seen?>(null);
  final _looking = ValueNotifier(true);
  late final AppLifecycleListener _lifecycle;
  StreamSubscription<Object?>? _on;

  /// Whether the user has been asked since this was opened. Who says no is not
  /// asked again when the app comes back.
  bool _asked = false;

  /// What [picture] fills.
  Size _space = Size.zero;

  @override
  ValueListenable<CameraState> get state => _state;

  @override
  Stream<String> get codes => _codes.stream;

  @override
  late final Widget picture = ListenableBuilder(
    listenable: Listenable.merge([_seen, _looking]),
    builder: (context, _) => LayoutBuilder(
      builder: (context, space) {
        _space = space.biggest;
        final seen = _seen.value;
        if (seen == null) return const ColoredBox(color: Color(0xff000000));
        return FittedBox(
          fit: BoxFit.cover,
          clipBehavior: Clip.hardEdge,
          child: SizedBox.fromSize(
            size: seen.upright,
            child: RotatedBox(
              quarterTurns: seen.drawnTurns,
              child: Texture(textureId: seen.texture, freeze: !_looking.value),
            ),
          ),
        );
      },
    ),
  );

  @override
  void pause() => _look(false);

  @override
  void resume() => _look(true);

  @override
  void close() {
    _lifecycle.dispose();
    _on?.cancel();
    _codes.close();
  }

  void _turnOn() {
    if (_on != null) return;
    _on = _events.receiveBroadcastStream(!_asked).listen(_onEvent);
    _asked = true;
    if (!_looking.value) _look(false);
  }

  void _turnOff() {
    _on?.cancel();
    _on = null;
    _seen.value = null;
    _state.value = CameraState.starting;
  }

  void _look(bool look) {
    _looking.value = look;
    // What is already on its way from there is left out below.
    _system.invokeMethod<void>('look', look);
  }

  void _onEvent(Object? event) {
    switch (event) {
      case {
        'what': 'picture',
        'texture': final int texture,
        'width': final int width,
        'height': final int height,
        'turns': final int turns,
        'drawnTurns': final int drawnTurns,
      }:
        _seen.value = _Seen(
          texture,
          Size(width.toDouble(), height.toDouble()),
          turns: turns,
          drawnTurns: drawnTurns,
        );
        _state.value = CameraState.running;
      case {
        'what': 'code',
        'text': final String text,
        'x': final double x,
        'y': final double y,
      }:
        final seen = _seen.value;
        if (_looking.value &&
            seen != null &&
            seen.shows(Offset(x, y), _space)) {
          _codes.add(text);
        }
      case {'what': final String state}:
        _seen.value = null;
        _state.value = CameraState.values.byName(state);
    }
  }
}

/// What the camera sees.
class _Seen {
  _Seen(
    this.texture,
    this.size, {
    required this.turns,
    required this.drawnTurns,
  });

  /// What [Texture] draws.
  final int texture;

  /// The size of the picture as it comes from the camera.
  final Size size;

  /// By how many quarters it is to be turned clockwise until it is upright.
  final int turns;

  /// How many of these are left to do when [Texture] draws it.
  final int drawnTurns;

  /// Its size then.
  Size get upright => turns.isOdd ? size.flipped : size;

  /// Whether the user sees what is at [point] while the picture covers
  /// [space]. The point is as the camera has it: from 0 to 1, from the top left.
  bool shows(Offset point, Size space) {
    final Offset(dx: x, dy: y) = point;
    final (across, down) = switch (turns) {
      0 => (x, y),
      1 => (1 - y, x),
      2 => (1 - x, 1 - y),
      _ => (y, 1 - x),
    };
    final part = applyBoxFit(BoxFit.cover, upright, space).source;
    return (across - 0.5).abs() * upright.width <= part.width / 2 &&
        (down - 0.5).abs() * upright.height <= part.height / 2;
  }
}
