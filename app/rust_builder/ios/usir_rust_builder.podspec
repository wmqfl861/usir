# SPDX-License-Identifier: AGPL-3.0-only
#
# The Flutter plugin on iOS: the core library (UsirCore.podspec) for the app,
# and where it keeps its data, for Dart.
Pod::Spec.new do |s|
  s.name             = 'usir_rust_builder'
  s.version          = '0.0.0'
  s.summary          = 'Builds the U社 core library into the app.'
  s.homepage         = 'https://github.com/wmqfl861/usir'
  s.license          = { :type => 'AGPL-3.0-only' }
  s.author           = { 'U社' => 'wp9' }

  s.source           = { :path => '.' }
  s.source_files     = 'Classes/**/*'
  s.dependency 'Flutter'
  s.dependency 'UsirCore'
  s.platform         = :ios, '15.0'
  s.swift_version    = '5.0'

  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
    # As in UsirCore.podspec.
    'EXCLUDED_ARCHS[sdk=iphonesimulator*]' => 'i386 x86_64',
  }
end
