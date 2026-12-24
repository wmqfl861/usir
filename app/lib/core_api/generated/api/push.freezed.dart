// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'push.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$NoticePlace {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoticePlace);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoticePlace()';
}


}

/// @nodoc
class $NoticePlaceCopyWith<$Res>  {
$NoticePlaceCopyWith(NoticePlace _, $Res Function(NoticePlace) __);
}


/// Adds pattern-matching-related methods to [NoticePlace].
extension NoticePlacePatterns on NoticePlace {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( NoticePlace_Chat value)?  chat,TResult Function( NoticePlace_Channel value)?  channel,required TResult orElse(),}){
final _that = this;
switch (_that) {
case NoticePlace_Chat() when chat != null:
return chat(_that);case NoticePlace_Channel() when channel != null:
return channel(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( NoticePlace_Chat value)  chat,required TResult Function( NoticePlace_Channel value)  channel,}){
final _that = this;
switch (_that) {
case NoticePlace_Chat():
return chat(_that);case NoticePlace_Channel():
return channel(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( NoticePlace_Chat value)?  chat,TResult? Function( NoticePlace_Channel value)?  channel,}){
final _that = this;
switch (_that) {
case NoticePlace_Chat() when chat != null:
return chat(_that);case NoticePlace_Channel() when channel != null:
return channel(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String chatId)?  chat,TResult Function( String communityId,  String channelId)?  channel,required TResult orElse(),}) {final _that = this;
switch (_that) {
case NoticePlace_Chat() when chat != null:
return chat(_that.chatId);case NoticePlace_Channel() when channel != null:
return channel(_that.communityId,_that.channelId);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String chatId)  chat,required TResult Function( String communityId,  String channelId)  channel,}) {final _that = this;
switch (_that) {
case NoticePlace_Chat():
return chat(_that.chatId);case NoticePlace_Channel():
return channel(_that.communityId,_that.channelId);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String chatId)?  chat,TResult? Function( String communityId,  String channelId)?  channel,}) {final _that = this;
switch (_that) {
case NoticePlace_Chat() when chat != null:
return chat(_that.chatId);case NoticePlace_Channel() when channel != null:
return channel(_that.communityId,_that.channelId);case _:
  return null;

}
}

}

/// @nodoc


class NoticePlace_Chat extends NoticePlace {
  const NoticePlace_Chat({required this.chatId}): super._();
  

/// See `ChatSummary::chat_id`.
 final  String chatId;

/// Create a copy of NoticePlace
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NoticePlace_ChatCopyWith<NoticePlace_Chat> get copyWith => _$NoticePlace_ChatCopyWithImpl<NoticePlace_Chat>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoticePlace_Chat&&(identical(other.chatId, chatId) || other.chatId == chatId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,chatId);
}

@override
String toString() {
    return 'NoticePlace.chat(chatId: $chatId)';
}


}

/// @nodoc
abstract mixin class $NoticePlace_ChatCopyWith<$Res> implements $NoticePlaceCopyWith<$Res> {
  factory $NoticePlace_ChatCopyWith(NoticePlace_Chat value, $Res Function(NoticePlace_Chat) _then) = _$NoticePlace_ChatCopyWithImpl;
@useResult
$Res call({
 String chatId
});




}
/// @nodoc
class _$NoticePlace_ChatCopyWithImpl<$Res>
    implements $NoticePlace_ChatCopyWith<$Res> {
  _$NoticePlace_ChatCopyWithImpl(this._self, this._then);

  final NoticePlace_Chat _self;
  final $Res Function(NoticePlace_Chat) _then;

/// Create a copy of NoticePlace
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? chatId = null,}) {
  return _then(NoticePlace_Chat(
chatId: null == chatId ? _self.chatId : chatId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class NoticePlace_Channel extends NoticePlace {
  const NoticePlace_Channel({required this.communityId, required this.channelId}): super._();
  

/// See `CommunityView::community_id`.
 final  String communityId;
/// See `ChannelView::key`.
 final  String channelId;

/// Create a copy of NoticePlace
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NoticePlace_ChannelCopyWith<NoticePlace_Channel> get copyWith => _$NoticePlace_ChannelCopyWithImpl<NoticePlace_Channel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoticePlace_Channel&&(identical(other.communityId, communityId) || other.communityId == communityId)&&(identical(other.channelId, channelId) || other.channelId == channelId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId,channelId);
}

@override
String toString() {
    return 'NoticePlace.channel(communityId: $communityId, channelId: $channelId)';
}


}

/// @nodoc
abstract mixin class $NoticePlace_ChannelCopyWith<$Res> implements $NoticePlaceCopyWith<$Res> {
  factory $NoticePlace_ChannelCopyWith(NoticePlace_Channel value, $Res Function(NoticePlace_Channel) _then) = _$NoticePlace_ChannelCopyWithImpl;
@useResult
$Res call({
 String communityId, String channelId
});




}
/// @nodoc
class _$NoticePlace_ChannelCopyWithImpl<$Res>
    implements $NoticePlace_ChannelCopyWith<$Res> {
  _$NoticePlace_ChannelCopyWithImpl(this._self, this._then);

  final NoticePlace_Channel _self;
  final $Res Function(NoticePlace_Channel) _then;

/// Create a copy of NoticePlace
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,Object? channelId = null,}) {
  return _then(NoticePlace_Channel(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$PushTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is PushTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'PushTarget()';
}


}

/// @nodoc
class $PushTargetCopyWith<$Res>  {
$PushTargetCopyWith(PushTarget _, $Res Function(PushTarget) __);
}


/// Adds pattern-matching-related methods to [PushTarget].
extension PushTargetPatterns on PushTarget {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( PushTarget_Apple value)?  apple,TResult Function( PushTarget_WebPush value)?  webPush,required TResult orElse(),}){
final _that = this;
switch (_that) {
case PushTarget_Apple() when apple != null:
return apple(_that);case PushTarget_WebPush() when webPush != null:
return webPush(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( PushTarget_Apple value)  apple,required TResult Function( PushTarget_WebPush value)  webPush,}){
final _that = this;
switch (_that) {
case PushTarget_Apple():
return apple(_that);case PushTarget_WebPush():
return webPush(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( PushTarget_Apple value)?  apple,TResult? Function( PushTarget_WebPush value)?  webPush,}){
final _that = this;
switch (_that) {
case PushTarget_Apple() when apple != null:
return apple(_that);case PushTarget_WebPush() when webPush != null:
return webPush(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( Uint8List token,  bool sandbox)?  apple,TResult Function( String endpoint)?  webPush,required TResult orElse(),}) {final _that = this;
switch (_that) {
case PushTarget_Apple() when apple != null:
return apple(_that.token,_that.sandbox);case PushTarget_WebPush() when webPush != null:
return webPush(_that.endpoint);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( Uint8List token,  bool sandbox)  apple,required TResult Function( String endpoint)  webPush,}) {final _that = this;
switch (_that) {
case PushTarget_Apple():
return apple(_that.token,_that.sandbox);case PushTarget_WebPush():
return webPush(_that.endpoint);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( Uint8List token,  bool sandbox)?  apple,TResult? Function( String endpoint)?  webPush,}) {final _that = this;
switch (_that) {
case PushTarget_Apple() when apple != null:
return apple(_that.token,_that.sandbox);case PushTarget_WebPush() when webPush != null:
return webPush(_that.endpoint);case _:
  return null;

}
}

}

/// @nodoc


class PushTarget_Apple extends PushTarget {
  const PushTarget_Apple({required this.token, required this.sandbox}): super._();
  

/// The device token.
 final  Uint8List token;
/// Whether the app was installed by Xcode, and has a token of Apple's
/// sandbox.
 final  bool sandbox;

/// Create a copy of PushTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PushTarget_AppleCopyWith<PushTarget_Apple> get copyWith => _$PushTarget_AppleCopyWithImpl<PushTarget_Apple>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is PushTarget_Apple&&const DeepCollectionEquality().equals(other.token, token)&&(identical(other.sandbox, sandbox) || other.sandbox == sandbox));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(token),sandbox);
}

@override
String toString() {
    return 'PushTarget.apple(token: $token, sandbox: $sandbox)';
}


}

/// @nodoc
abstract mixin class $PushTarget_AppleCopyWith<$Res> implements $PushTargetCopyWith<$Res> {
  factory $PushTarget_AppleCopyWith(PushTarget_Apple value, $Res Function(PushTarget_Apple) _then) = _$PushTarget_AppleCopyWithImpl;
@useResult
$Res call({
 Uint8List token, bool sandbox
});




}
/// @nodoc
class _$PushTarget_AppleCopyWithImpl<$Res>
    implements $PushTarget_AppleCopyWith<$Res> {
  _$PushTarget_AppleCopyWithImpl(this._self, this._then);

  final PushTarget_Apple _self;
  final $Res Function(PushTarget_Apple) _then;

/// Create a copy of PushTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? token = null,Object? sandbox = null,}) {
  return _then(PushTarget_Apple(
token: null == token ? _self.token : token // ignore: cast_nullable_to_non_nullable
as Uint8List,sandbox: null == sandbox ? _self.sandbox : sandbox // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class PushTarget_WebPush extends PushTarget {
  const PushTarget_WebPush({required this.endpoint}): super._();
  

/// The address that belongs to this phone (the endpoint). It has to be
/// one that takes pushes from the holder of the constant
/// `push_vapid_public_key` only.
 final  String endpoint;

/// Create a copy of PushTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PushTarget_WebPushCopyWith<PushTarget_WebPush> get copyWith => _$PushTarget_WebPushCopyWithImpl<PushTarget_WebPush>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is PushTarget_WebPush&&(identical(other.endpoint, endpoint) || other.endpoint == endpoint));
}


@override
int get hashCode {
    return Object.hash(runtimeType,endpoint);
}

@override
String toString() {
    return 'PushTarget.webPush(endpoint: $endpoint)';
}


}

/// @nodoc
abstract mixin class $PushTarget_WebPushCopyWith<$Res> implements $PushTargetCopyWith<$Res> {
  factory $PushTarget_WebPushCopyWith(PushTarget_WebPush value, $Res Function(PushTarget_WebPush) _then) = _$PushTarget_WebPushCopyWithImpl;
@useResult
$Res call({
 String endpoint
});




}
/// @nodoc
class _$PushTarget_WebPushCopyWithImpl<$Res>
    implements $PushTarget_WebPushCopyWith<$Res> {
  _$PushTarget_WebPushCopyWithImpl(this._self, this._then);

  final PushTarget_WebPush _self;
  final $Res Function(PushTarget_WebPush) _then;

/// Create a copy of PushTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? endpoint = null,}) {
  return _then(PushTarget_WebPush(
endpoint: null == endpoint ? _self.endpoint : endpoint // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$PushWay {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is PushWay);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'PushWay()';
}


}

/// @nodoc
class $PushWayCopyWith<$Res>  {
$PushWayCopyWith(PushWay _, $Res Function(PushWay) __);
}


/// Adds pattern-matching-related methods to [PushWay].
extension PushWayPatterns on PushWay {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( PushWay_Apple value)?  apple,TResult Function( PushWay_Google value)?  google,TResult Function( PushWay_UnifiedPush value)?  unifiedPush,required TResult orElse(),}){
final _that = this;
switch (_that) {
case PushWay_Apple() when apple != null:
return apple(_that);case PushWay_Google() when google != null:
return google(_that);case PushWay_UnifiedPush() when unifiedPush != null:
return unifiedPush(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( PushWay_Apple value)  apple,required TResult Function( PushWay_Google value)  google,required TResult Function( PushWay_UnifiedPush value)  unifiedPush,}){
final _that = this;
switch (_that) {
case PushWay_Apple():
return apple(_that);case PushWay_Google():
return google(_that);case PushWay_UnifiedPush():
return unifiedPush(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( PushWay_Apple value)?  apple,TResult? Function( PushWay_Google value)?  google,TResult? Function( PushWay_UnifiedPush value)?  unifiedPush,}){
final _that = this;
switch (_that) {
case PushWay_Apple() when apple != null:
return apple(_that);case PushWay_Google() when google != null:
return google(_that);case PushWay_UnifiedPush() when unifiedPush != null:
return unifiedPush(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  apple,TResult Function()?  google,TResult Function( String service)?  unifiedPush,required TResult orElse(),}) {final _that = this;
switch (_that) {
case PushWay_Apple() when apple != null:
return apple();case PushWay_Google() when google != null:
return google();case PushWay_UnifiedPush() when unifiedPush != null:
return unifiedPush(_that.service);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  apple,required TResult Function()  google,required TResult Function( String service)  unifiedPush,}) {final _that = this;
switch (_that) {
case PushWay_Apple():
return apple();case PushWay_Google():
return google();case PushWay_UnifiedPush():
return unifiedPush(_that.service);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  apple,TResult? Function()?  google,TResult? Function( String service)?  unifiedPush,}) {final _that = this;
switch (_that) {
case PushWay_Apple() when apple != null:
return apple();case PushWay_Google() when google != null:
return google();case PushWay_UnifiedPush() when unifiedPush != null:
return unifiedPush(_that.service);case _:
  return null;

}
}

}

/// @nodoc


class PushWay_Apple extends PushWay {
  const PushWay_Apple(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is PushWay_Apple);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'PushWay.apple()';
}


}




/// @nodoc


class PushWay_Google extends PushWay {
  const PushWay_Google(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is PushWay_Google);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'PushWay.google()';
}


}




/// @nodoc


class PushWay_UnifiedPush extends PushWay {
  const PushWay_UnifiedPush({required this.service}): super._();
  

/// The host of the push service, such as `ntfy.sh`.
 final  String service;

/// Create a copy of PushWay
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$PushWay_UnifiedPushCopyWith<PushWay_UnifiedPush> get copyWith => _$PushWay_UnifiedPushCopyWithImpl<PushWay_UnifiedPush>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is PushWay_UnifiedPush&&(identical(other.service, service) || other.service == service));
}


@override
int get hashCode {
    return Object.hash(runtimeType,service);
}

@override
String toString() {
    return 'PushWay.unifiedPush(service: $service)';
}


}

/// @nodoc
abstract mixin class $PushWay_UnifiedPushCopyWith<$Res> implements $PushWayCopyWith<$Res> {
  factory $PushWay_UnifiedPushCopyWith(PushWay_UnifiedPush value, $Res Function(PushWay_UnifiedPush) _then) = _$PushWay_UnifiedPushCopyWithImpl;
@useResult
$Res call({
 String service
});




}
/// @nodoc
class _$PushWay_UnifiedPushCopyWithImpl<$Res>
    implements $PushWay_UnifiedPushCopyWith<$Res> {
  _$PushWay_UnifiedPushCopyWithImpl(this._self, this._then);

  final PushWay_UnifiedPush _self;
  final $Res Function(PushWay_UnifiedPush) _then;

/// Create a copy of PushWay
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? service = null,}) {
  return _then(PushWay_UnifiedPush(
service: null == service ? _self.service : service // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
