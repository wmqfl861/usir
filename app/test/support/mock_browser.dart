// SPDX-License-Identifier: AGPL-3.0-only

import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

import '../scenarios/google_sign_up.dart';

/// The browser in which the user of the mock core library [core] logs in to
/// Google or Apple as `me@example.org`.
LoginInBrowser mockBrowser(MockUsirApp core) => LoginInBrowser((page) async {
  const link = 'https://usir.example/oidc#state=x&id_token=a.b.c';
  const email = 'me@example.org';
  core.links[link] = const LinkTarget.loginCallback(email: email);
  return link;
});
