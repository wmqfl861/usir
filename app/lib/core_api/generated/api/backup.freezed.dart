// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'backup.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$MigrationState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MigrationState()';
}


}

/// @nodoc
class $MigrationStateCopyWith<$Res>  {
$MigrationStateCopyWith(MigrationState _, $Res Function(MigrationState) __);
}


/// Adds pattern-matching-related methods to [MigrationState].
extension MigrationStatePatterns on MigrationState {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( MigrationState_ShowQrCode value)?  showQrCode,TResult Function( MigrationState_Connecting value)?  connecting,TResult Function( MigrationState_ShowNumbers value)?  showNumbers,TResult Function( MigrationState_EnterNumbers value)?  enterNumbers,TResult Function( MigrationState_Transferring value)?  transferring,TResult Function( MigrationState_Done value)?  done,TResult Function( MigrationState_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case MigrationState_ShowQrCode() when showQrCode != null:
return showQrCode(_that);case MigrationState_Connecting() when connecting != null:
return connecting(_that);case MigrationState_ShowNumbers() when showNumbers != null:
return showNumbers(_that);case MigrationState_EnterNumbers() when enterNumbers != null:
return enterNumbers(_that);case MigrationState_Transferring() when transferring != null:
return transferring(_that);case MigrationState_Done() when done != null:
return done(_that);case MigrationState_Failed() when failed != null:
return failed(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( MigrationState_ShowQrCode value)  showQrCode,required TResult Function( MigrationState_Connecting value)  connecting,required TResult Function( MigrationState_ShowNumbers value)  showNumbers,required TResult Function( MigrationState_EnterNumbers value)  enterNumbers,required TResult Function( MigrationState_Transferring value)  transferring,required TResult Function( MigrationState_Done value)  done,required TResult Function( MigrationState_Failed value)  failed,}){
final _that = this;
switch (_that) {
case MigrationState_ShowQrCode():
return showQrCode(_that);case MigrationState_Connecting():
return connecting(_that);case MigrationState_ShowNumbers():
return showNumbers(_that);case MigrationState_EnterNumbers():
return enterNumbers(_that);case MigrationState_Transferring():
return transferring(_that);case MigrationState_Done():
return done(_that);case MigrationState_Failed():
return failed(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( MigrationState_ShowQrCode value)?  showQrCode,TResult? Function( MigrationState_Connecting value)?  connecting,TResult? Function( MigrationState_ShowNumbers value)?  showNumbers,TResult? Function( MigrationState_EnterNumbers value)?  enterNumbers,TResult? Function( MigrationState_Transferring value)?  transferring,TResult? Function( MigrationState_Done value)?  done,TResult? Function( MigrationState_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case MigrationState_ShowQrCode() when showQrCode != null:
return showQrCode(_that);case MigrationState_Connecting() when connecting != null:
return connecting(_that);case MigrationState_ShowNumbers() when showNumbers != null:
return showNumbers(_that);case MigrationState_EnterNumbers() when enterNumbers != null:
return enterNumbers(_that);case MigrationState_Transferring() when transferring != null:
return transferring(_that);case MigrationState_Done() when done != null:
return done(_that);case MigrationState_Failed() when failed != null:
return failed(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( MigrationQrCode code)?  showQrCode,TResult Function()?  connecting,TResult Function( String digits)?  showNumbers,TResult Function()?  enterNumbers,TResult Function( TaskProgress progress)?  transferring,TResult Function( TransferReport report)?  done,TResult Function( UsirError error)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case MigrationState_ShowQrCode() when showQrCode != null:
return showQrCode(_that.code);case MigrationState_Connecting() when connecting != null:
return connecting();case MigrationState_ShowNumbers() when showNumbers != null:
return showNumbers(_that.digits);case MigrationState_EnterNumbers() when enterNumbers != null:
return enterNumbers();case MigrationState_Transferring() when transferring != null:
return transferring(_that.progress);case MigrationState_Done() when done != null:
return done(_that.report);case MigrationState_Failed() when failed != null:
return failed(_that.error);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( MigrationQrCode code)  showQrCode,required TResult Function()  connecting,required TResult Function( String digits)  showNumbers,required TResult Function()  enterNumbers,required TResult Function( TaskProgress progress)  transferring,required TResult Function( TransferReport report)  done,required TResult Function( UsirError error)  failed,}) {final _that = this;
switch (_that) {
case MigrationState_ShowQrCode():
return showQrCode(_that.code);case MigrationState_Connecting():
return connecting();case MigrationState_ShowNumbers():
return showNumbers(_that.digits);case MigrationState_EnterNumbers():
return enterNumbers();case MigrationState_Transferring():
return transferring(_that.progress);case MigrationState_Done():
return done(_that.report);case MigrationState_Failed():
return failed(_that.error);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( MigrationQrCode code)?  showQrCode,TResult? Function()?  connecting,TResult? Function( String digits)?  showNumbers,TResult? Function()?  enterNumbers,TResult? Function( TaskProgress progress)?  transferring,TResult? Function( TransferReport report)?  done,TResult? Function( UsirError error)?  failed,}) {final _that = this;
switch (_that) {
case MigrationState_ShowQrCode() when showQrCode != null:
return showQrCode(_that.code);case MigrationState_Connecting() when connecting != null:
return connecting();case MigrationState_ShowNumbers() when showNumbers != null:
return showNumbers(_that.digits);case MigrationState_EnterNumbers() when enterNumbers != null:
return enterNumbers();case MigrationState_Transferring() when transferring != null:
return transferring(_that.progress);case MigrationState_Done() when done != null:
return done(_that.report);case MigrationState_Failed() when failed != null:
return failed(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class MigrationState_ShowQrCode extends MigrationState {
  const MigrationState_ShowQrCode({required this.code}): super._();
  

/// The QR code.
 final  MigrationQrCode code;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MigrationState_ShowQrCodeCopyWith<MigrationState_ShowQrCode> get copyWith => _$MigrationState_ShowQrCodeCopyWithImpl<MigrationState_ShowQrCode>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState_ShowQrCode&&(identical(other.code, code) || other.code == code));
}


@override
int get hashCode {
    return Object.hash(runtimeType,code);
}

@override
String toString() {
    return 'MigrationState.showQrCode(code: $code)';
}


}

/// @nodoc
abstract mixin class $MigrationState_ShowQrCodeCopyWith<$Res> implements $MigrationStateCopyWith<$Res> {
  factory $MigrationState_ShowQrCodeCopyWith(MigrationState_ShowQrCode value, $Res Function(MigrationState_ShowQrCode) _then) = _$MigrationState_ShowQrCodeCopyWithImpl;
@useResult
$Res call({
 MigrationQrCode code
});




}
/// @nodoc
class _$MigrationState_ShowQrCodeCopyWithImpl<$Res>
    implements $MigrationState_ShowQrCodeCopyWith<$Res> {
  _$MigrationState_ShowQrCodeCopyWithImpl(this._self, this._then);

  final MigrationState_ShowQrCode _self;
  final $Res Function(MigrationState_ShowQrCode) _then;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? code = null,}) {
  return _then(MigrationState_ShowQrCode(
code: null == code ? _self.code : code // ignore: cast_nullable_to_non_nullable
as MigrationQrCode,
  ));
}


}

/// @nodoc


class MigrationState_Connecting extends MigrationState {
  const MigrationState_Connecting(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState_Connecting);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MigrationState.connecting()';
}


}




/// @nodoc


class MigrationState_ShowNumbers extends MigrationState {
  const MigrationState_ShowNumbers({required this.digits}): super._();
  

/// The digits.
 final  String digits;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MigrationState_ShowNumbersCopyWith<MigrationState_ShowNumbers> get copyWith => _$MigrationState_ShowNumbersCopyWithImpl<MigrationState_ShowNumbers>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState_ShowNumbers&&(identical(other.digits, digits) || other.digits == digits));
}


@override
int get hashCode {
    return Object.hash(runtimeType,digits);
}

@override
String toString() {
    return 'MigrationState.showNumbers(digits: $digits)';
}


}

/// @nodoc
abstract mixin class $MigrationState_ShowNumbersCopyWith<$Res> implements $MigrationStateCopyWith<$Res> {
  factory $MigrationState_ShowNumbersCopyWith(MigrationState_ShowNumbers value, $Res Function(MigrationState_ShowNumbers) _then) = _$MigrationState_ShowNumbersCopyWithImpl;
@useResult
$Res call({
 String digits
});




}
/// @nodoc
class _$MigrationState_ShowNumbersCopyWithImpl<$Res>
    implements $MigrationState_ShowNumbersCopyWith<$Res> {
  _$MigrationState_ShowNumbersCopyWithImpl(this._self, this._then);

  final MigrationState_ShowNumbers _self;
  final $Res Function(MigrationState_ShowNumbers) _then;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? digits = null,}) {
  return _then(MigrationState_ShowNumbers(
digits: null == digits ? _self.digits : digits // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class MigrationState_EnterNumbers extends MigrationState {
  const MigrationState_EnterNumbers(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState_EnterNumbers);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MigrationState.enterNumbers()';
}


}




/// @nodoc


class MigrationState_Transferring extends MigrationState {
  const MigrationState_Transferring({required this.progress}): super._();
  

/// How far it is, as with [`TransferTask::progress`].
 final  TaskProgress progress;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MigrationState_TransferringCopyWith<MigrationState_Transferring> get copyWith => _$MigrationState_TransferringCopyWithImpl<MigrationState_Transferring>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState_Transferring&&(identical(other.progress, progress) || other.progress == progress));
}


@override
int get hashCode {
    return Object.hash(runtimeType,progress);
}

@override
String toString() {
    return 'MigrationState.transferring(progress: $progress)';
}


}

/// @nodoc
abstract mixin class $MigrationState_TransferringCopyWith<$Res> implements $MigrationStateCopyWith<$Res> {
  factory $MigrationState_TransferringCopyWith(MigrationState_Transferring value, $Res Function(MigrationState_Transferring) _then) = _$MigrationState_TransferringCopyWithImpl;
@useResult
$Res call({
 TaskProgress progress
});




}
/// @nodoc
class _$MigrationState_TransferringCopyWithImpl<$Res>
    implements $MigrationState_TransferringCopyWith<$Res> {
  _$MigrationState_TransferringCopyWithImpl(this._self, this._then);

  final MigrationState_Transferring _self;
  final $Res Function(MigrationState_Transferring) _then;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? progress = null,}) {
  return _then(MigrationState_Transferring(
progress: null == progress ? _self.progress : progress // ignore: cast_nullable_to_non_nullable
as TaskProgress,
  ));
}


}

/// @nodoc


class MigrationState_Done extends MigrationState {
  const MigrationState_Done({required this.report}): super._();
  

/// What came over.
 final  TransferReport report;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MigrationState_DoneCopyWith<MigrationState_Done> get copyWith => _$MigrationState_DoneCopyWithImpl<MigrationState_Done>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState_Done&&(identical(other.report, report) || other.report == report));
}


@override
int get hashCode {
    return Object.hash(runtimeType,report);
}

@override
String toString() {
    return 'MigrationState.done(report: $report)';
}


}

/// @nodoc
abstract mixin class $MigrationState_DoneCopyWith<$Res> implements $MigrationStateCopyWith<$Res> {
  factory $MigrationState_DoneCopyWith(MigrationState_Done value, $Res Function(MigrationState_Done) _then) = _$MigrationState_DoneCopyWithImpl;
@useResult
$Res call({
 TransferReport report
});




}
/// @nodoc
class _$MigrationState_DoneCopyWithImpl<$Res>
    implements $MigrationState_DoneCopyWith<$Res> {
  _$MigrationState_DoneCopyWithImpl(this._self, this._then);

  final MigrationState_Done _self;
  final $Res Function(MigrationState_Done) _then;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? report = null,}) {
  return _then(MigrationState_Done(
report: null == report ? _self.report : report // ignore: cast_nullable_to_non_nullable
as TransferReport,
  ));
}


}

/// @nodoc


class MigrationState_Failed extends MigrationState {
  const MigrationState_Failed({required this.error}): super._();
  

/// Why; `ErrorKind::Cancelled` when the user stopped it on either
/// phone. When the new phone has no space for everything, only that
/// one says so; for the old one it is interrupted.
 final  UsirError error;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MigrationState_FailedCopyWith<MigrationState_Failed> get copyWith => _$MigrationState_FailedCopyWithImpl<MigrationState_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MigrationState_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'MigrationState.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $MigrationState_FailedCopyWith<$Res> implements $MigrationStateCopyWith<$Res> {
  factory $MigrationState_FailedCopyWith(MigrationState_Failed value, $Res Function(MigrationState_Failed) _then) = _$MigrationState_FailedCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$MigrationState_FailedCopyWithImpl<$Res>
    implements $MigrationState_FailedCopyWith<$Res> {
  _$MigrationState_FailedCopyWithImpl(this._self, this._then);

  final MigrationState_Failed _self;
  final $Res Function(MigrationState_Failed) _then;

/// Create a copy of MigrationState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(MigrationState_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
  ));
}


}

// dart format on
