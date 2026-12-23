// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'app.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$LinkTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkTarget()';
}


}

/// @nodoc
class $LinkTargetCopyWith<$Res>  {
$LinkTargetCopyWith(LinkTarget _, $Res Function(LinkTarget) __);
}


/// Adds pattern-matching-related methods to [LinkTarget].
extension LinkTargetPatterns on LinkTarget {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( LinkTarget_User value)?  user,TResult Function( LinkTarget_Community value)?  community,TResult Function( LinkTarget_VerifiedInPerson value)?  verifiedInPerson,TResult Function( LinkTarget_Migration value)?  migration,TResult Function( LinkTarget_LoginCallback value)?  loginCallback,TResult Function( LinkTarget_Web value)?  web,TResult Function( LinkTarget_NotHere value)?  notHere,required TResult orElse(),}){
final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that);case LinkTarget_Community() when community != null:
return community(_that);case LinkTarget_VerifiedInPerson() when verifiedInPerson != null:
return verifiedInPerson(_that);case LinkTarget_Migration() when migration != null:
return migration(_that);case LinkTarget_LoginCallback() when loginCallback != null:
return loginCallback(_that);case LinkTarget_Web() when web != null:
return web(_that);case LinkTarget_NotHere() when notHere != null:
return notHere(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( LinkTarget_User value)  user,required TResult Function( LinkTarget_Community value)  community,required TResult Function( LinkTarget_VerifiedInPerson value)  verifiedInPerson,required TResult Function( LinkTarget_Migration value)  migration,required TResult Function( LinkTarget_LoginCallback value)  loginCallback,required TResult Function( LinkTarget_Web value)  web,required TResult Function( LinkTarget_NotHere value)  notHere,}){
final _that = this;
switch (_that) {
case LinkTarget_User():
return user(_that);case LinkTarget_Community():
return community(_that);case LinkTarget_VerifiedInPerson():
return verifiedInPerson(_that);case LinkTarget_Migration():
return migration(_that);case LinkTarget_LoginCallback():
return loginCallback(_that);case LinkTarget_Web():
return web(_that);case LinkTarget_NotHere():
return notHere(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( LinkTarget_User value)?  user,TResult? Function( LinkTarget_Community value)?  community,TResult? Function( LinkTarget_VerifiedInPerson value)?  verifiedInPerson,TResult? Function( LinkTarget_Migration value)?  migration,TResult? Function( LinkTarget_LoginCallback value)?  loginCallback,TResult? Function( LinkTarget_Web value)?  web,TResult? Function( LinkTarget_NotHere value)?  notHere,}){
final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that);case LinkTarget_Community() when community != null:
return community(_that);case LinkTarget_VerifiedInPerson() when verifiedInPerson != null:
return verifiedInPerson(_that);case LinkTarget_Migration() when migration != null:
return migration(_that);case LinkTarget_LoginCallback() when loginCallback != null:
return loginCallback(_that);case LinkTarget_Web() when web != null:
return web(_that);case LinkTarget_NotHere() when notHere != null:
return notHere(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String userId,  String serverName,  bool askFirst)?  user,TResult Function( String communityId,  String serverName,  bool askFirst)?  community,TResult Function( String userId)?  verifiedInPerson,TResult Function( String deviceId)?  migration,TResult Function()?  loginCallback,TResult Function( String url,  String host)?  web,TResult Function( LinkKind kind)?  notHere,required TResult orElse(),}) {final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that.userId,_that.serverName,_that.askFirst);case LinkTarget_Community() when community != null:
return community(_that.communityId,_that.serverName,_that.askFirst);case LinkTarget_VerifiedInPerson() when verifiedInPerson != null:
return verifiedInPerson(_that.userId);case LinkTarget_Migration() when migration != null:
return migration(_that.deviceId);case LinkTarget_LoginCallback() when loginCallback != null:
return loginCallback();case LinkTarget_Web() when web != null:
return web(_that.url,_that.host);case LinkTarget_NotHere() when notHere != null:
return notHere(_that.kind);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String userId,  String serverName,  bool askFirst)  user,required TResult Function( String communityId,  String serverName,  bool askFirst)  community,required TResult Function( String userId)  verifiedInPerson,required TResult Function( String deviceId)  migration,required TResult Function()  loginCallback,required TResult Function( String url,  String host)  web,required TResult Function( LinkKind kind)  notHere,}) {final _that = this;
switch (_that) {
case LinkTarget_User():
return user(_that.userId,_that.serverName,_that.askFirst);case LinkTarget_Community():
return community(_that.communityId,_that.serverName,_that.askFirst);case LinkTarget_VerifiedInPerson():
return verifiedInPerson(_that.userId);case LinkTarget_Migration():
return migration(_that.deviceId);case LinkTarget_LoginCallback():
return loginCallback();case LinkTarget_Web():
return web(_that.url,_that.host);case LinkTarget_NotHere():
return notHere(_that.kind);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String userId,  String serverName,  bool askFirst)?  user,TResult? Function( String communityId,  String serverName,  bool askFirst)?  community,TResult? Function( String userId)?  verifiedInPerson,TResult? Function( String deviceId)?  migration,TResult? Function()?  loginCallback,TResult? Function( String url,  String host)?  web,TResult? Function( LinkKind kind)?  notHere,}) {final _that = this;
switch (_that) {
case LinkTarget_User() when user != null:
return user(_that.userId,_that.serverName,_that.askFirst);case LinkTarget_Community() when community != null:
return community(_that.communityId,_that.serverName,_that.askFirst);case LinkTarget_VerifiedInPerson() when verifiedInPerson != null:
return verifiedInPerson(_that.userId);case LinkTarget_Migration() when migration != null:
return migration(_that.deviceId);case LinkTarget_LoginCallback() when loginCallback != null:
return loginCallback();case LinkTarget_Web() when web != null:
return web(_that.url,_that.host);case LinkTarget_NotHere() when notHere != null:
return notHere(_that.kind);case _:
  return null;

}
}

}

/// @nodoc


class LinkTarget_User extends LinkTarget {
  const LinkTarget_User({required this.userId, required this.serverName, required this.askFirst}): super._();
  

/// The account; opaque.
 final  String userId;
/// The server it is on, to show.
 final  String serverName;
/// The server is not the user's own. Asking it for the profile tells
/// it that someone opened this very link and on which server they
/// are, so the app first shows `server_name` and the account and
/// asks.
 final  bool askFirst;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_UserCopyWith<LinkTarget_User> get copyWith => _$LinkTarget_UserCopyWithImpl<LinkTarget_User>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_User&&(identical(other.userId, userId) || other.userId == userId)&&(identical(other.serverName, serverName) || other.serverName == serverName)&&(identical(other.askFirst, askFirst) || other.askFirst == askFirst));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId,serverName,askFirst);
}

@override
String toString() {
    return 'LinkTarget.user(userId: $userId, serverName: $serverName, askFirst: $askFirst)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_UserCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_UserCopyWith(LinkTarget_User value, $Res Function(LinkTarget_User) _then) = _$LinkTarget_UserCopyWithImpl;
@useResult
$Res call({
 String userId, String serverName, bool askFirst
});




}
/// @nodoc
class _$LinkTarget_UserCopyWithImpl<$Res>
    implements $LinkTarget_UserCopyWith<$Res> {
  _$LinkTarget_UserCopyWithImpl(this._self, this._then);

  final LinkTarget_User _self;
  final $Res Function(LinkTarget_User) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,Object? serverName = null,Object? askFirst = null,}) {
  return _then(LinkTarget_User(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,serverName: null == serverName ? _self.serverName : serverName // ignore: cast_nullable_to_non_nullable
as String,askFirst: null == askFirst ? _self.askFirst : askFirst // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class LinkTarget_Community extends LinkTarget {
  const LinkTarget_Community({required this.communityId, required this.serverName, required this.askFirst}): super._();
  

/// The community; opaque.
 final  String communityId;
/// The server it is on, to show.
 final  String serverName;
/// As with [`Self::User`]: the app asks before it fetches the
/// preview.
 final  bool askFirst;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_CommunityCopyWith<LinkTarget_Community> get copyWith => _$LinkTarget_CommunityCopyWithImpl<LinkTarget_Community>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_Community&&(identical(other.communityId, communityId) || other.communityId == communityId)&&(identical(other.serverName, serverName) || other.serverName == serverName)&&(identical(other.askFirst, askFirst) || other.askFirst == askFirst));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId,serverName,askFirst);
}

@override
String toString() {
    return 'LinkTarget.community(communityId: $communityId, serverName: $serverName, askFirst: $askFirst)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_CommunityCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_CommunityCopyWith(LinkTarget_Community value, $Res Function(LinkTarget_Community) _then) = _$LinkTarget_CommunityCopyWithImpl;
@useResult
$Res call({
 String communityId, String serverName, bool askFirst
});




}
/// @nodoc
class _$LinkTarget_CommunityCopyWithImpl<$Res>
    implements $LinkTarget_CommunityCopyWith<$Res> {
  _$LinkTarget_CommunityCopyWithImpl(this._self, this._then);

  final LinkTarget_Community _self;
  final $Res Function(LinkTarget_Community) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,Object? serverName = null,Object? askFirst = null,}) {
  return _then(LinkTarget_Community(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,serverName: null == serverName ? _self.serverName : serverName // ignore: cast_nullable_to_non_nullable
as String,askFirst: null == askFirst ? _self.askFirst : askFirst // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class LinkTarget_VerifiedInPerson extends LinkTarget {
  const LinkTarget_VerifiedInPerson({required this.userId}): super._();
  

/// The account; opaque.
 final  String userId;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_VerifiedInPersonCopyWith<LinkTarget_VerifiedInPerson> get copyWith => _$LinkTarget_VerifiedInPersonCopyWithImpl<LinkTarget_VerifiedInPerson>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_VerifiedInPerson&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'LinkTarget.verifiedInPerson(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_VerifiedInPersonCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_VerifiedInPersonCopyWith(LinkTarget_VerifiedInPerson value, $Res Function(LinkTarget_VerifiedInPerson) _then) = _$LinkTarget_VerifiedInPersonCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$LinkTarget_VerifiedInPersonCopyWithImpl<$Res>
    implements $LinkTarget_VerifiedInPersonCopyWith<$Res> {
  _$LinkTarget_VerifiedInPersonCopyWithImpl(this._self, this._then);

  final LinkTarget_VerifiedInPerson _self;
  final $Res Function(LinkTarget_VerifiedInPerson) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(LinkTarget_VerifiedInPerson(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LinkTarget_Migration extends LinkTarget {
  const LinkTarget_Migration({required this.deviceId}): super._();
  

/// The identifier that the new phone shows as well.
 final  String deviceId;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_MigrationCopyWith<LinkTarget_Migration> get copyWith => _$LinkTarget_MigrationCopyWithImpl<LinkTarget_Migration>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_Migration&&(identical(other.deviceId, deviceId) || other.deviceId == deviceId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,deviceId);
}

@override
String toString() {
    return 'LinkTarget.migration(deviceId: $deviceId)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_MigrationCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_MigrationCopyWith(LinkTarget_Migration value, $Res Function(LinkTarget_Migration) _then) = _$LinkTarget_MigrationCopyWithImpl;
@useResult
$Res call({
 String deviceId
});




}
/// @nodoc
class _$LinkTarget_MigrationCopyWithImpl<$Res>
    implements $LinkTarget_MigrationCopyWith<$Res> {
  _$LinkTarget_MigrationCopyWithImpl(this._self, this._then);

  final LinkTarget_Migration _self;
  final $Res Function(LinkTarget_Migration) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? deviceId = null,}) {
  return _then(LinkTarget_Migration(
deviceId: null == deviceId ? _self.deviceId : deviceId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LinkTarget_LoginCallback extends LinkTarget {
  const LinkTarget_LoginCallback(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_LoginCallback);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkTarget.loginCallback()';
}


}




/// @nodoc


class LinkTarget_Web extends LinkTarget {
  const LinkTarget_Web({required this.url, required this.host}): super._();
  

/// The address.
 final  String url;
/// The host in it.
 final  String host;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_WebCopyWith<LinkTarget_Web> get copyWith => _$LinkTarget_WebCopyWithImpl<LinkTarget_Web>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_Web&&(identical(other.url, url) || other.url == url)&&(identical(other.host, host) || other.host == host));
}


@override
int get hashCode {
    return Object.hash(runtimeType,url,host);
}

@override
String toString() {
    return 'LinkTarget.web(url: $url, host: $host)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_WebCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_WebCopyWith(LinkTarget_Web value, $Res Function(LinkTarget_Web) _then) = _$LinkTarget_WebCopyWithImpl;
@useResult
$Res call({
 String url, String host
});




}
/// @nodoc
class _$LinkTarget_WebCopyWithImpl<$Res>
    implements $LinkTarget_WebCopyWith<$Res> {
  _$LinkTarget_WebCopyWithImpl(this._self, this._then);

  final LinkTarget_Web _self;
  final $Res Function(LinkTarget_Web) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? url = null,Object? host = null,}) {
  return _then(LinkTarget_Web(
url: null == url ? _self.url : url // ignore: cast_nullable_to_non_nullable
as String,host: null == host ? _self.host : host // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LinkTarget_NotHere extends LinkTarget {
  const LinkTarget_NotHere({required this.kind}): super._();
  

/// What it is.
 final  LinkKind kind;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkTarget_NotHereCopyWith<LinkTarget_NotHere> get copyWith => _$LinkTarget_NotHereCopyWithImpl<LinkTarget_NotHere>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkTarget_NotHere&&(identical(other.kind, kind) || other.kind == kind));
}


@override
int get hashCode {
    return Object.hash(runtimeType,kind);
}

@override
String toString() {
    return 'LinkTarget.notHere(kind: $kind)';
}


}

/// @nodoc
abstract mixin class $LinkTarget_NotHereCopyWith<$Res> implements $LinkTargetCopyWith<$Res> {
  factory $LinkTarget_NotHereCopyWith(LinkTarget_NotHere value, $Res Function(LinkTarget_NotHere) _then) = _$LinkTarget_NotHereCopyWithImpl;
@useResult
$Res call({
 LinkKind kind
});




}
/// @nodoc
class _$LinkTarget_NotHereCopyWithImpl<$Res>
    implements $LinkTarget_NotHereCopyWith<$Res> {
  _$LinkTarget_NotHereCopyWithImpl(this._self, this._then);

  final LinkTarget_NotHere _self;
  final $Res Function(LinkTarget_NotHere) _then;

/// Create a copy of LinkTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? kind = null,}) {
  return _then(LinkTarget_NotHere(
kind: null == kind ? _self.kind : kind // ignore: cast_nullable_to_non_nullable
as LinkKind,
  ));
}


}

// dart format on
