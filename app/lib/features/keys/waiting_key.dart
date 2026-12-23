// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';

/// The key identity that waits on this phone after the user left before the
/// end: one that was made here and has not been registered, one whose account
/// the server has already ([NewKey.registered]), or one that nobody can use
/// here. While there is one, neither can another be made nor the user log in
/// with one.
class WaitingKey extends ChangeNotifier {
  WaitingKey(this._auth) {
    unawaited(look());
  }

  final AuthApi _auth;
  bool _disposed = false;
  NewKey? _key;
  String? _problem;

  /// The key that waits to be registered, or to log in with.
  NewKey? get key => _key;

  /// Why the key cannot be used: [KeyErrorCodes.unreadable] or
  /// [KeyErrorCodes.newer].
  String? get problem => _problem;

  /// Whether there is one.
  bool get isThere => _key != null || _problem != null;

  /// Looks again.
  Future<void> look() async {
    NewKey? key;
    String? problem;
    try {
      key = await _auth.unregisteredKeyIdentity();
    } on UsirError catch (error) {
      switch (error.code) {
        case KeyErrorCodes.unreadable || KeyErrorCodes.newer:
          problem = error.code;
      }
    }
    if (_disposed) return;
    _key = key;
    _problem = problem;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

/// On the first page, what became of [waiting], and what to do with it.
/// [waiting] is there.
class WaitingKeyCard extends StatefulWidget {
  const WaitingKeyCard({
    super.key,
    required this.waiting,
    required this.onContinue,
  });

  /// The key.
  final WaitingKey waiting;

  /// Goes on with the key; shows its own error when it fails.
  final Future<void> Function(NewKey key) onContinue;

  @override
  State<WaitingKeyCard> createState() => _WaitingKeyCardState();
}

class _WaitingKeyCardState extends State<WaitingKeyCard> {
  final _continue = UserAction();
  final _drop = UserAction();

  @override
  void dispose() {
    _continue.dispose();
    _drop.dispose();
    super.dispose();
  }

  Future<void> _onDrop(String text) async {
    final texts = KeysLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    final sure = await confirm(
      context,
      title: texts.keysDropTitle,
      text: text,
      confirmLabel: texts.keysWaitingDrop,
      danger: true,
    );
    if (!sure || !mounted) return;
    _continue.clear();
    await _drop.run(() async {
      await auth.discardKeyIdentity();
      await widget.waiting.look();
    });
  }

  @override
  Widget build(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_continue, _drop]),
      builder: (context, _) {
        final key = widget.waiting.key;
        if (key == null && widget.waiting.problem == KeyErrorCodes.newer) {
          return NoticeCard(text: texts.keysNewer);
        }
        final (title, text, goOn, dropText) = switch (key) {
          null => (
            texts.keysUnreadableTitle,
            texts.keysUnreadableText,
            null,
            texts.keysUnreadableDropText,
          ),
          final key when key.registered() => (
            texts.keysHereTitle,
            texts.keysHereText(key.serverName()),
            texts.keysHereLogIn,
            texts.keysHereDropText,
          ),
          final key => (
            texts.keysWaitingTitle,
            texts.keysWaitingText(key.serverName()),
            texts.keysWaitingGo,
            texts.keysDropText,
          ),
        };
        final busy = _continue.running || _drop.running;
        final error = _continue.error ?? _drop.error;
        return NoticeCard(
          tone: key == null || error != null ? Tone.warning : Tone.info,
          title: title,
          text: [
            text,
            if (error != null) storedKeyErrorText(context, error),
          ].join('\n\n'),
          actions: [
            if (key != null && goOn != null)
              UsirButton(
                key: const Key('waitingKey.go'),
                label: goOn,
                rank: ButtonRank.plain,
                expand: false,
                busy: _continue.running,
                onPressed: busy
                    ? null
                    : () => _continue.run(() => widget.onContinue(key)),
              ),
            UsirButton(
              key: const Key('waitingKey.drop'),
              label: texts.keysWaitingDrop,
              rank: ButtonRank.plain,
              danger: true,
              expand: false,
              busy: _drop.running,
              onPressed: busy ? null : () => _onDrop(dropText),
            ),
          ],
        );
      },
    );
  }
}
