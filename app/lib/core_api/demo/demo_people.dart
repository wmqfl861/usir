// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';

/// The people of the demo data, all of them invented. Their account IDs have
/// the shape of real ones (contracts/formats/account-id.md) on servers that
/// cannot exist (RFC 2606).
enum DemoPerson {
  /// The account that is signed in.
  me('@uujzdegxdncf32epf:usir.example', '林小满'),
  yuan('@u3dhodzdocis2jhtl:usir.example', '周予安'),
  ada('@ugmxgedn73u55xtpl:community.example', 'Ada Ellis'),
  jiaming('@upft7v4seh2kvj72c:usir.example', '陈家明'),
  shuqing('@ueuvw75efr6edt4sy:usir.example', '沈书晴'),
  gu('@uwb5wkh7dnsipzz7f:usir.example', '老顾'),
  hemiao('@uk4zri3r2wyojfljo:usir.example', '何苗'),
  tomas('@uoa7lqsaj2xuid5zz:community.example', 'Tomás Rey'),
  zhiyuan('@uzzg6zdmen4khvdga:usir.example', '许知远'),
  mika('@u66tfjgvq6kbnxjbt:community.example', 'Mika'),
  songci('@ufqxkwovompzom7wb:usir.example', '宋词'),
  yelan('@ubr6qmw4wxfogo6mv:usir.example', '叶兰'),
  noor('@ui3mnbqnspuq2idw5:community.example', 'Noor'),
  xiaotang('@udpmrcg4be4umr46p:usir.example', '小唐'),

  /// Two with a key identity.
  fangxiao('@kqm4i2hz4uep3enthjxjqi5ogz7kok3zv:usir.example', '方晓'),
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
