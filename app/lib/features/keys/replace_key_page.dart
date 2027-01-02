// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../../generated/usir_error_codes.g.dart';
import '../../shell/app_lock.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'key_backup_page.dart';
import 'key_setup.dart';
import 'key_texts.dart';
import 'l10n/keys_localizations.dart';
import 'replace_key_parts.dart';

/// Puts a new key in the place of the one that a key identity has, for when
/// somebody else may have seen that: says what this does and what it cannot
/// do, has the user make a backup of the new key, and puts it in place.
///
/// The core library keeps how far this has come, also when the app is
/// closed ([SecurityState.keyReplacement]), and the page begins there. Once
/// the server has been told, it goes on by itself, whether the user stays
/// here or not.
class ReplaceKeyPage extends StatefulWidget {
  const ReplaceKeyPage({super.key});

  @override
  State<ReplaceKeyPage> createState() => _ReplaceKeyPageState();
}

class _ReplaceKeyPageState extends State<ReplaceKeyPage> {
  /// Makes the new key, up to where the user comes back from its backup.
  final _make = UserAction();

  /// The same with one that waits on this phone already.
  final _open = UserAction();
  final _drop = UserAction();
  final _replace = UserTask();

  /// The new key, once the user has shown that this phone is theirs.
  KeySetup? _setup;

  /// Whether the user has checked a backup of it.
  bool _isBackedUp = false;

  /// Whether it is in place.
  bool _isDone = false;

  @override
  void dispose() {
    _make.dispose();
    _open.dispose();
    _drop.dispose();
    _replace.dispose();
    super.dispose();
  }

  Future<bool> _isOwner() =>
      confirmOwner(context, reason: KeysLocalizations.of(context).keysReplace);

  Future<void> _onMake() async {
    if (!await _isOwner() || !mounted) return;
    final security = CoreScope.of(context).security();
    final language = wordLanguage(context);
    await _make.run(() async {
      _setup = _setUp(
        security,
        await security.prepareKeyReplacement(language: language),
      );
      await _backUp();
    });
  }

  /// Goes on with the new key that waits.
  Future<void> _onOpen() async {
    if (_setup == null && !await _isOwner()) return;
    if (!mounted) return;
    final security = CoreScope.of(context).security();
    await _open.run(() async {
      if (_setup == null) {
        final key = await security.newKey();
        // Gone meanwhile, which the page shows on its own.
        if (key == null) return;
        _isBackedUp = await key.backedUp();
        _setup = _setUp(security, key);
      }
      if (!_isBackedUp) await _backUp();
    });
  }

  KeySetup _setUp(SecurityApi security, NewKey key) => KeySetup(
    key: key,
    replaces: true,
    makeAnother: (language) async {
      await security.discardNewKey();
      return security.prepareKeyReplacement(language: language);
    },
    onBackedUp: (from) {
      if (!mounted) return;
      setState(() => _isBackedUp = true);
      backToPage(context, from: from);
    },
  );

  /// Has the user make a backup; ends when they are back.
  Future<void> _backUp() async {
    if (!mounted) return;
    await openPage<void>(context, KeyBackupPage(setup: _setup!));
  }

  Future<void> _onDrop() async {
    final texts = KeysLocalizations.of(context);
    final security = CoreScope.of(context).security();
    final sure = await confirm(
      context,
      title: texts.keysReplaceDropTitle,
      text: texts.keysReplaceDropText,
      confirmLabel: texts.keysWaitingDrop,
      danger: true,
    );
    if (!sure || !mounted) return;
    if (!await _drop.run(security.discardNewKey) || !mounted) return;
    toast(context, texts.keysReplaceDropped);
    closePageOf<void>(context);
  }

  Future<void> _onReplace() async {
    if (await _isOwner() && mounted) await _goOn();
  }

  /// Puts it in place, or goes on with that, which nobody can stop any more.
  Future<void> _goOn() async {
    final security = CoreScope.of(context).security();
    final isDone = await _replace.run(() async {
      final task = await security.replaceKey();
      await _replace.follow(
        task.wait(),
        progress: task.progress(),
        stop: task.cancel,
      );
    });
    if (isDone && mounted) setState(() => _isDone = true);
  }

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.security().securityState(),
    builder: (context, state) => ListenableBuilder(
      listenable: Listenable.merge([_make, _open, _drop, _replace]),
      builder: (context, _) => state == null
          ? const Scaffold(body: PageLoading())
          : _page(context, state),
    ),
  );

  Widget _page(BuildContext context, SecurityState state) {
    if (_isDone) return const KeyReplacedPage();
    if (_replace.error?.code
        case UsirErrorCodes.authKeyRotationConflict ||
            UsirErrorCodes.authKeySuperseded) {
      return const AccountTakenPage();
    }
    if (_replace.running || state.keyReplacement == KeyReplacement.underWay) {
      return ReplacingKeyPage(task: _replace, goOn: _goOn);
    }
    if (state.alerts.contains(SecurityAlert.keyReplaced)) {
      return const KeyReplacedPage();
    }
    return switch (state.keyReplacement) {
      // Under the first backup the page stays what the user came from.
      KeyReplacement.prepared when !_make.running =>
        _isBackedUp ? _ready(context) : _waiting(context),
      _ => _before(context, state),
    };
  }

  /// There is no new key yet.
  Widget _before(BuildContext context, SecurityState state) {
    final texts = KeysLocalizations.of(context);
    return StepPage(
      heading: texts.keysReplace,
      intro: texts.keysReplaceIntro,
      actions: [
        UsirButton(
          key: const Key('replaceKey.make'),
          label: texts.keysReplaceMake,
          busy: _make.running,
          onPressed: _onMake,
        ),
      ],
      children: [
        if (state.alerts.contains(SecurityAlert.updateNeeded))
          NoticeCard(
            tone: Tone.warning,
            title: texts.keysReplaceUpdate,
            text: texts.keysReplaceUpdateText,
          ),
        const ReplaceKeyEffects(),
        ?_error(_make.error, (error) => storedKeyErrorText(context, error)),
      ],
    );
  }

  /// There is one, whose backup is still to be made or checked.
  Widget _waiting(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return StepPage(
      heading: texts.keysReplaceWaiting,
      intro: texts.keysReplaceWaitingText,
      actions: [
        UsirButton(
          key: const Key('replaceKey.open'),
          label: texts.keysWaitingGo,
          busy: _open.running,
          onPressed: _drop.running ? null : _onOpen,
        ),
        _dropButton(texts),
      ],
      children: [
        ?_error(
          _open.error ?? _drop.error,
          (error) => newKeyErrorText(context, error),
        ),
      ],
    );
  }

  /// All that is left is to put it in place.
  Widget _ready(BuildContext context) {
    final texts = KeysLocalizations.of(context);
    return StepPage(
      heading: texts.keysReplaceReady,
      intro: texts.keysReplaceReadyText,
      actions: [
        UsirButton(
          key: const Key('replaceKey.go'),
          label: texts.keysReplaceGo,
          onPressed: _drop.running ? null : _onReplace,
        ),
        _dropButton(texts),
      ],
      children: [
        NoticeCard(
          tone: Tone.warning,
          title: texts.keysReplaceKeepOld,
          text: texts.keysReplaceKeepOldText,
        ),
        ?_error(
          _replace.error ?? _drop.error,
          (error) => newKeyErrorText(context, error),
        ),
      ],
    );
  }

  Widget _dropButton(KeysLocalizations texts) => UsirButton(
    key: const Key('replaceKey.drop'),
    label: texts.keysReplaceDrop,
    rank: ButtonRank.plain,
    busy: _drop.running,
    onPressed: _open.running ? null : _onDrop,
  );

  static Widget? _error(UsirError? error, String Function(UsirError) text) =>
      error == null ? null : ErrorNotice(error: error, text: text(error));
}
