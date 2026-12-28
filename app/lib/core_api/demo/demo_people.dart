// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';

import '../../generated/usir_constants.g.dart';

/// The people of the demo data, all of them invented. Their account IDs have
/// the shape of real ones (contracts/formats/account-id.md) on the official
/// server and on one that cannot exist (RFC 2606).
enum DemoPerson {
  /// The account that is signed in.
  me('@uujzdegxdncf32epf:${UsirConstants.officialServerName}', '林小满'),
  yuan('@u3dhodzdocis2jhtl:${UsirConstants.officialServerName}', '周予安'),
  ada('@ugmxgedn73u55xtpl:community.example', 'Ada Ellis'),
  jiaming('@upft7v4seh2kvj72c:${UsirConstants.officialServerName}', '陈家明'),
  shuqing('@ueuvw75efr6edt4sy:${UsirConstants.officialServerName}', '沈书晴'),
  gu('@uwb5wkh7dnsipzz7f:${UsirConstants.officialServerName}', '老顾'),
  hemiao('@uk4zri3r2wyojfljo:${UsirConstants.officialServerName}', '何苗'),
  tomas('@uoa7lqsaj2xuid5zz:community.example', 'Tomás Rey'),
  zhiyuan('@uzzg6zdmen4khvdga:${UsirConstants.officialServerName}', '许知远'),
  mika('@u66tfjgvq6kbnxjbt:community.example', 'Mika'),
  songci('@ufqxkwovompzom7wb:${UsirConstants.officialServerName}', '宋词'),
  yelan('@ubr6qmw4wxfogo6mv:${UsirConstants.officialServerName}', '叶兰'),
  noor('@ui3mnbqnspuq2idw5:community.example', 'Noor'),
  xiaotang('@udpmrcg4be4umr46p:${UsirConstants.officialServerName}', '小唐'),

  /// Two with a key identity.
  fangxiao(
    '@kqm4i2hz4uep3enthjxjqi5ogz7kok3zv:${UsirConstants.officialServerName}',
    '方晓',
  ),
  qiao('@krdl3erbfqfoeqh5av2ricphkqdlmttns:community.example', '乔'),

  /// One without a name.
  nameless('@u2ijb4lajlj6hdu6g:community.example', null);

  const DemoPerson(this.id, this.nickname);

  /// The account.
  final String id;

  /// The display name.
  final String? nickname;

  /// The server the account is on.
  String get server => id.substring(id.indexOf(':') + 1);
}

/// The moment [ago] before now, as C1 gives times: in milliseconds since the
/// Unix epoch. Tests stop the clock with `withClock`.
int demoTime(Duration ago) => clock.now().subtract(ago).millisecondsSinceEpoch;
