// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/widgets.dart';

import '../../core_api/generated/api/auth.dart';
import '../../core_api/generated/api/error.dart';
import '../../generated/usir_constants.g.dart';
import '../../generated/usir_error_codes.g.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';

/// The error codes of the core library that logging in adds
/// (`core/usir-ffi/src/api/auth.rs`); those of the server are in
/// `UsirErrorCodes`.
abstract final class LoginErrorCodes {
  /// What was typed is no server name; the code of every module for
  /// something typed that is not valid.
  static const invalidInput = 'USIR_CLIENT_INVALID_INPUT';

  /// Not a server that the app can use.
  static const serverUnsupported = 'USIR_LOGIN_SERVER_UNSUPPORTED';

  /// The server calls itself by another name.
  static const serverMismatch = 'USIR_LOGIN_SERVER_MISMATCH';

  /// No code can go to this address.
  static const addressInvalid = 'USIR_LOGIN_ADDRESS_INVALID';

  /// The login was for another account than the one on this phone.
  static const otherAccount = 'USIR_LOGIN_OTHER_ACCOUNT';

  /// Google or Apple sent the user back without letting them in.
  static const serviceFailed = 'USIR_LOGIN_SERVICE_FAILED';

  /// The account was deleted, or the operator of the server closed it.
  static const deactivated = 'M_USER_DEACTIVATED';

  /// The new login passphrase is too easy to guess.
  static const guardWeak = 'M_WEAK_PASSWORD';
}

/// The name of [method], such as "Email".
String loginMethodName(BuildContext context, LoginMethod method) {
  final texts = AccountLocalizations.of(context);
  return switch (method) {
    LoginMethod.email => texts.accountMethodEmail,
    LoginMethod.phone => texts.accountMethodPhone,
    LoginMethod.google => texts.accountMethodGoogle,
    LoginMethod.apple => texts.accountMethodApple,
    LoginMethod.key => texts.accountMethodKey,
  };
}

/// The names of [methods] in one line.
String loginMethodNames(BuildContext context, Iterable<LoginMethod> methods) {
  final texts = AccountLocalizations.of(context);
  return [
    for (final (index, method) in methods.indexed)
      if (index == 0)
        loginMethodName(context, method)
      else
        texts.accountMethodInList(method.name),
  ].join(texts.accountListComma);
}

/// How an account logs in, and with which address or whose account there, as
/// far as that is known.
(LoginMethod, String?) loginOf(LoginIdentity identity) => switch (identity) {
  LoginIdentity_Email(:final address) => (LoginMethod.email, address),
  LoginIdentity_Phone(:final number) => (LoginMethod.phone, number),
  LoginIdentity_Google(:final email) => (LoginMethod.google, email),
  LoginIdentity_Apple(:final email) => (LoginMethod.apple, email),
  LoginIdentity_Key() => (LoginMethod.key, null),
};

/// The way of logging in with an account of [service].
LoginMethod serviceMethod(LoginService service) => switch (service) {
  LoginService.google => LoginMethod.google,
  LoginService.apple => LoginMethod.apple,
};

/// The name of [service].
String serviceName(BuildContext context, LoginService service) {
  final texts = AccountLocalizations.of(context);
  return switch (service) {
    LoginService.google => texts.accountServiceGoogle,
    LoginService.apple => texts.accountServiceApple,
  };
}

/// What to tell the user when the server called [name] cannot be used.
String serverErrorText(BuildContext context, UsirError error, String name) {
  final texts = AccountLocalizations.of(context);
  return switch (error.code) {
    LoginErrorCodes.invalidInput => texts.accountErrorNotServerName,
    LoginErrorCodes.serverUnsupported => texts.accountErrorServerUnsupported(
      name,
    ),
    LoginErrorCodes.serverMismatch => texts.accountErrorServerMismatch(name),
    // There is a server, so the name is right.
    CoreErrorCodes.certificateDate => errorText(context, error),
    // The official name is not typed, so it is right.
    _
        when error.kind == ErrorKind.network &&
            name != UsirConstants.officialServerName =>
      texts.accountErrorServerUnreachable(name),
    _ => errorText(context, error),
  };
}

/// What to tell the user when a login with [method] did not get under way: no
/// code was sent, or the login service could not be asked.
String startErrorText(
  BuildContext context,
  UsirError error,
  LoginMethod method,
) {
  final texts = AccountLocalizations.of(context);
  final wait = retryAfter(error);
  return switch (error.code) {
    LoginErrorCodes.addressInvalid =>
      method == LoginMethod.phone
          ? texts.accountErrorPhoneInvalid
          : texts.accountErrorEmailInvalid,
    UsirErrorCodes.authMethodDisabled => texts.accountErrorMethodDisabled(
      method.name,
    ),
    UsirErrorCodes.authInviteCodeInvalid => texts.accountErrorInviteInvalid,
    UsirErrorCodes.authDeliveryLimitExceeded =>
      wait == null
          ? texts.accountErrorTooManyCodes
          : texts.accountErrorTooManyCodesWait(waitText(context, wait)),
    UsirErrorCodes.authDeliveryFailed => texts.accountErrorDelivery,
    _ => errorText(context, error),
  };
}

/// What to tell the user when logging in with [method] failed.
String logInErrorText(
  BuildContext context,
  UsirError error,
  LoginMethod method,
) {
  final texts = AccountLocalizations.of(context);
  return switch (error.code) {
    UsirErrorCodes.authCodeInvalid => switch (error.params?.attemptsLeft) {
      null => texts.accountErrorCodeInvalid,
      final left => texts.accountErrorCodeInvalidLeft(left),
    },
    UsirErrorCodes.authCodeExpired => texts.accountErrorCodeExpired,
    UsirErrorCodes.authLoginGuardInvalid => switch (retryAfter(error)) {
      null => texts.accountErrorGuardInvalid,
      final wait => texts.accountErrorGuardWait(waitText(context, wait)),
    },
    UsirErrorCodes.authMethodDisabled => texts.accountErrorNoSignUp(
      method.name,
    ),
    UsirErrorCodes.authInviteCodeRequired => texts.accountErrorInviteRequired(
      method.name,
    ),
    UsirErrorCodes.authInviteCodeInvalid => texts.accountErrorInviteInvalid,
    LoginErrorCodes.deactivated => texts.accountErrorDeleted,
    LoginErrorCodes.otherAccount => texts.accountErrorOtherAccount,
    _ => errorText(context, error),
  };
}

/// What to tell the user when what [service] answered did not log them in.
String serviceErrorText(
  BuildContext context,
  UsirError error,
  LoginService service,
) {
  final texts = AccountLocalizations.of(context);
  final name = serviceName(context, service);
  return switch (error.code) {
    LoginErrorCodes.serviceFailed => texts.accountErrorServiceFailed(name),
    UsirErrorCodes.authOidcTokenInvalid ||
    UsirErrorCodes.authOidcNonceMismatch => texts.accountErrorServiceAnswer(
      name,
    ),
    LoginErrorCodes.invalidInput => texts.accountErrorServiceExpired,
    UsirErrorCodes.authInviteCodeRequired => texts.accountErrorServiceInvite(
      name,
    ),
    _ => logInErrorText(context, error, serviceMethod(service)),
  };
}

/// [startErrorText] for logging in again to the account that was on this
/// phone, which has no other way of logging in than [method].
String startAgainErrorText(
  BuildContext context,
  UsirError error,
  LoginMethod method,
) => error.code == UsirErrorCodes.authMethodDisabled
    ? AccountLocalizations.of(context).accountErrorWayClosed(method.name)
    : startErrorText(context, error, method);

/// What to tell the user when logging in again with [method] to the account
/// that was on this phone failed. No other way of logging in is suggested,
/// as it has none, and an error about signing up means that it is gone.
String logInAgainErrorText(
  BuildContext context,
  UsirError error,
  LoginMethod method,
) {
  final texts = AccountLocalizations.of(context);
  final service = switch (method) {
    LoginMethod.google => serviceName(context, LoginService.google),
    LoginMethod.apple => serviceName(context, LoginService.apple),
    LoginMethod.email || LoginMethod.phone || LoginMethod.key => null,
  };
  return switch (error.code) {
    LoginErrorCodes.otherAccount when service != null =>
      texts.accountErrorNotSameAccount(service),
    LoginErrorCodes.otherAccount ||
    UsirErrorCodes.authMethodDisabled ||
    UsirErrorCodes.authInviteCodeRequired => texts.accountErrorGone,
    LoginErrorCodes.serviceFailed when service != null =>
      texts.accountErrorReauthFailed(service),
    UsirErrorCodes.authOidcTokenInvalid || UsirErrorCodes.authOidcNonceMismatch
        when service != null =>
      texts.accountErrorReauthAnswer(service),
    LoginErrorCodes.invalidInput when service != null =>
      texts.accountErrorServiceExpired,
    _ => logInErrorText(context, error, method),
  };
}
