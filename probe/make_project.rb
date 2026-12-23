require 'xcodeproj'
project = Xcodeproj::Project.new('Probe.xcodeproj')
app = project.new_target(:application, 'Probe', :ios, '15.0', nil, :swift)
service = project.new_target(:app_extension, 'Service', :ios, '15.0', nil, :swift)
app.add_file_references(%w[App.swift Launcher.m].map { |f| project.main_group.new_file(f) })
project.main_group.new_file('Launcher.h')
service.add_file_references([project.main_group.new_file('Service.swift')])
app.add_dependency(service)
embed = app.new_copy_files_build_phase('Embed Foundation Extensions')
embed.symbol_dst_subfolder_spec = :plug_ins
file = embed.add_file_reference(service.product_reference)
file.settings = { 'ATTRIBUTES' => ['RemoveHeadersOnCopy'] }
common = {
  'SWIFT_VERSION' => '5.0', 'CODE_SIGN_STYLE' => 'Automatic', 'CODE_SIGN_IDENTITY' => '-',
  'CODE_SIGN_ENTITLEMENTS' => 'Group.entitlements', 'GENERATE_INFOPLIST_FILE' => 'YES',
  'MARKETING_VERSION' => '1.0', 'CURRENT_PROJECT_VERSION' => '1', 'PRODUCT_NAME' => '$(TARGET_NAME)',
}
app.build_configurations.each do |c|
  c.build_settings.merge!(common, 'PRODUCT_BUNDLE_IDENTIFIER' => 'org.usir.probe',
                          'INFOPLIST_KEY_UILaunchScreen_Generation' => 'YES',
                          'SWIFT_OBJC_BRIDGING_HEADER' => 'Launcher.h')
end
service.build_configurations.each do |c|
  c.build_settings.merge!(common, 'PRODUCT_BUNDLE_IDENTIFIER' => 'org.usir.probe.Service',
                          'INFOPLIST_FILE' => 'Service-Info.plist', 'SKIP_INSTALL' => 'YES',
                          'APPLICATION_EXTENSION_API_ONLY' => 'YES')
end
project.save
