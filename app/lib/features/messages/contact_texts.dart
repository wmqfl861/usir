// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/security.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'l10n/messages_localizations.dart';

/// The core library's error codes of contacts' identities
/// (`core/usir-ffi/src/api/security.rs`).
abstract final class ContactErrorCodes {
  /// The identity is no longer what the user was shown.
  static const checkChanged = 'USIR_SECURITY_CHECK_CHANGED';

  /// There is nothing the user could confirm.
  static const notConfirmable = 'USIR_SECURITY_NOT_CONFIRMABLE';

  /// The QR code that the user scanned in person names another identity than
  /// the servers show.
  static const inPersonMismatch = 'USIR_SECURITY_IN_PERSON_MISMATCH';

  /// What the servers show of the contact, or the QR code, is in a format
  /// that this version of the app does not know.
  static const newerVersion = 'USIR_LINK_NEWER_VERSION';
}

/// What to tell the user when the identity of a contact could not be looked
/// up or confirmed.
String contactErrorText(BuildContext context, UsirError error) {
  final texts = MessagesLocalizations.of(context);
  return switch (error) {
    UsirError(code: ContactErrorCodes.checkChanged) =>
      texts.messagesContactChangedAgain,
    UsirError(code: ContactErrorCodes.notConfirmable) =>
      texts.messagesContactNotConfirmable,
    UsirError(kind: ErrorKind.notFound) => texts.messagesContactGone,
    _ => texts.messagesContactUnknown(errorText(context, error)),
  };
}

/// One thing that the app says about the identity of a contact.
@immutable
class IdentityRemark {
  const IdentityRemark({
    required this.id,
    this.tone = Tone.info,
    required this.title,
    required this.text,
    this.advice = const [],
  });

  /// Names it for tests.
  final String id;

  /// How serious it is.
  final Tone tone;

  /// The point of it.
  final String title;

  /// What it means.
  final String text;

  /// What follows from it, and what the user can do.
  final List<String> advice;
}

/// What the app says about a contact's identity, and what the user can do
/// about it.
extension ContactIdentityTexts on ContactIdentity {
  /// Whether private messages and invitations go to it.
  bool get reachable => switch (state) {
    ContactIdentityState_Fine() => true,
    ContactIdentityState_Unproven() => verifiedInPerson,
    _ => false,
  };

  /// Whether scanning the QR code on their phone tells the user more than
  /// they know now.
  bool get verifiable {
    // Only our app shows that code.
    if (kind == AccountKind.other) return false;
    return switch (state) {
      ContactIdentityState_Fine() ||
      ContactIdentityState_Unproven() => linkMismatch || !verifiedInPerson,
      ContactIdentityState_Changed() ||
      ContactIdentityState_Unconfirmed() => true,
      // The app cannot read the proof, so scanning does not pass either.
      ContactIdentityState_Warning(:final reason) =>
        reason != WarningReason.updateNeeded,
      // There is no code yet, or it is just about to change.
      ContactIdentityState_NotSetUp() ||
      ContactIdentityState_Updating() => false,
    };
  }

  /// Everything there is to say, the most important first.
  List<IdentityRemark> remarks(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return [
      if (notAsScanned)
        IdentityRemark(
          id: 'scanned',
          tone: Tone.danger,
          title: texts.messagesContactScanned,
          text: texts.messagesContactScannedText,
          advice: [
            // Where something else is wrong as well, that has its own.
            if (state case ContactIdentityState_Changed(
              change: IdentityChange_NotAsScanned(),
            ))
              texts.messagesContactScannedAsk,
          ],
        ),
      if (linkMismatch)
        IdentityRemark(
          id: 'link',
          tone: Tone.danger,
          title: texts.messagesContactLink,
          text: texts.messagesContactLinkText,
        ),
      if (reachable && verifiedInPerson)
        IdentityRemark(
          id: 'verified',
          tone: Tone.success,
          title: texts.messagesContactVerified,
          text: texts.messagesContactVerifiedText,
          advice: [texts.messagesContactWatch],
        ),
      ?_state(texts),
    ];
  }

  /// What its state says; `null` where the other remarks say it all.
  IdentityRemark? _state(MessagesLocalizations texts) => switch (state) {
    ContactIdentityState_Fine() when verifiedInPerson || linkMismatch => null,
    ContactIdentityState_Fine() => IdentityRemark(
      id: 'fine',
      title: texts.messagesContactFine,
      text: switch (kind) {
        AccountKind.regular => texts.messagesContactFineText,
        AccountKind.keyIdentity => texts.messagesContactFineKey,
        AccountKind.other => texts.messagesContactFineOther,
      },
      advice: [texts.messagesContactWatch],
    ),
    ContactIdentityState_NotSetUp() => IdentityRemark(
      id: 'notSetUp',
      title: texts.messagesContactNotSetUp,
      text: texts.messagesContactNotSetUpText,
    ),
    ContactIdentityState_Changed(:final change, :final wasVerifiedInPerson) =>
      _changed(texts, change, wasVerifiedInPerson: wasVerifiedInPerson),
    ContactIdentityState_Unconfirmed() => IdentityRemark(
      id: 'unconfirmed',
      tone: Tone.warning,
      title: texts.messagesContactUnconfirmed,
      text: texts.messagesContactUnconfirmedText,
      advice: [texts.messagesContactUnconfirmedAsk],
    ),
    ContactIdentityState_Updating() => IdentityRemark(
      id: 'updating',
      title: texts.messagesContactUpdating,
      text: texts.messagesContactUpdatingText,
    ),
    ContactIdentityState_Unproven() => IdentityRemark(
      id: 'unproven',
      tone: verifiedInPerson ? Tone.info : Tone.warning,
      title: texts.messagesContactUnproven,
      text: texts.messagesContactUnprovenText,
      advice: [
        if (verifiedInPerson)
          texts.messagesContactUnprovenVerified
        else
          texts.messagesContactUnprovenAsk,
      ],
    ),
    ContactIdentityState_Warning(:final reason) => _warning(texts, reason),
  };

  IdentityRemark? _changed(
    MessagesLocalizations texts,
    IdentityChange change, {
    required bool wasVerifiedInPerson,
  }) {
    final what = switch (change) {
      IdentityChange_Reset() => (
        'reset',
        texts.messagesContactReset,
        // The server of a key identity cannot put another one in its place.
        kind == AccountKind.keyIdentity
            ? texts.messagesContactResetKey
            : texts.messagesContactResetText,
      ),
      IdentityChange_KeyReplaced() => (
        'keyReplaced',
        texts.messagesContactKeyReplaced,
        texts.messagesContactKeyReplacedText,
      ),
      IdentityChange_OtherAccount() => (
        'otherAccount',
        texts.messagesContactOtherAccount,
        texts.messagesContactOtherAccountText,
      ),
      IdentityChange_NotAsScanned() => null,
    };
    if (what == null) return null;
    final (id, title, text) = what;
    return IdentityRemark(
      id: id,
      tone: Tone.warning,
      title: title,
      text: text,
      advice: [
        if (change case IdentityChange_OtherAccount(rechecked: false))
          texts.messagesContactOtherUnchecked,
        if (wasVerifiedInPerson) texts.messagesContactMeetAgain,
        texts.messagesContactAsk,
      ],
    );
  }

  static IdentityRemark _warning(
    MessagesLocalizations texts,
    WarningReason reason,
  ) {
    final (title, text, advice) = switch (reason) {
      // Scanning would not pass either: the app cannot read the proof.
      WarningReason.updateNeeded => (
        texts.messagesContactUpdateNeeded,
        texts.messagesContactUpdateNeededText,
        texts.messagesContactAfterUpdate,
      ),
      WarningReason.keyLeaked => (
        texts.messagesContactKeyLeaked,
        texts.messagesContactKeyLeakedText,
        texts.messagesContactScan,
      ),
      // It passes once the contact's app has published the proof again.
      WarningReason.notRight => (
        texts.messagesContactNotRight,
        texts.messagesContactNotRightText,
        texts.messagesContactScanOnline,
      ),
    };
    return IdentityRemark(
      id: reason.name,
      tone: Tone.danger,
      title: title,
      text: text,
      advice: [advice],
    );
  }
}
