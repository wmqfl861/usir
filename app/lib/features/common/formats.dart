// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import 'l10n/common_localizations.dart';

/// When something happened, as short as a list shows it: the time today,
/// "yesterday", the day of the week in the last seven days, and the date
/// before that, with the year unless it is this one.
String listTime(BuildContext context, DateTime time) {
  final language = Localizations.localeOf(context).languageCode;
  time = time.toLocal();
  final now = clock.now().toLocal();
  final days = _daysBetween(time, now);
  if (days == 0) return _timeOfDay(context, language).format(time);
  if (days == 1) return CommonLocalizations.of(context).commonYesterday;
  if (days > 1 && days < 7) return DateFormat.EEEE(language).format(time);
  if (time.year == now.year) return DateFormat.MMMd(language).format(time);
  return DateFormat.yMMMd(language).format(time);
}

/// The time of day as the phone is set: 14:05 or 2:05 PM.
String timeOfDay(BuildContext context, DateTime time) => _timeOfDay(
  context,
  Localizations.localeOf(context).languageCode,
).format(time.toLocal());

/// When something happened, with the date and the time.
String fullTime(BuildContext context, DateTime time) =>
    '${fullDate(context, time)} ${timeOfDay(context, time)}';

/// The day on which something happened, with the year.
String fullDate(BuildContext context, DateTime time) =>
    DateFormat.yMMMd(Localizations.localeOf(context).languageCode)
        .format(time.toLocal());

DateFormat _timeOfDay(BuildContext context, String language) =>
    MediaQuery.alwaysUse24HourFormatOf(context)
    ? DateFormat.Hm(language)
    : DateFormat.jm(language);

/// How many midnights lie between two local times. Counted in UTC, where
/// every day has 24 hours.
int _daysBetween(DateTime from, DateTime to) => DateTime.utc(
  to.year,
  to.month,
  to.day,
).difference(DateTime.utc(from.year, from.month, from.day)).inDays;

/// A size in bytes, such as "1.5 MB", in units of 1024 as the limits of the
/// servers are.
String byteSize(BuildContext context, int bytes) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  var value = bytes.toDouble();
  var unit = 0;
  // From 1023.95 on, one digit after the point would round up to 1024.
  while (value >= 1023.95 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  final number = NumberFormat(
    '0.#',
    Localizations.localeOf(context).languageCode,
  ).format(value);
  return '$number ${units[unit]}';
}

/// The server that the account [userId] is on: `usir.example` for
/// `@someone:usir.example`.
String serverOfAccount(String userId) =>
    userId.substring(userId.indexOf(':') + 1);
