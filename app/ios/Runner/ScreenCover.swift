// SPDX-License-Identifier: AGPL-3.0-only

import UIKit

/// Covers the app where others could see what must stay on this phone: in the
/// list of recent apps, and while somebody records or mirrors the screen. iOS
/// does not let an app keep itself out of either, or out of screenshots.
@MainActor
final class ScreenCover {
  static let shared = ScreenCover()

  /// What Dart wants out of recordings and the list of recent apps, and out of
  /// that list alone.
  var hidesScreen = false { didSet { update() } }
  var hidesInRecentApps = false { didSet { update() } }

  /// The scene is inactive when something is in front of it, such as a dialog
  /// of the system, and also when the user is on the way to the list of
  /// recent apps: iOS does not say which.
  enum Stage { case active, inactive, background }
  private var stage = Stage.inactive
  private var isAskingOwner = false

  private weak var scene: UIWindowScene?
  private var cover: UIWindow?

  /// The one scene of the app.
  func start(in scene: UIWindowScene) {
    self.scene = scene
    if #available(iOS 17, *) {
      scene.registerForTraitChanges([UITraitSceneCaptureState.self]) { [weak self] (_: UIWindowScene, _) in
        self?.update()
      }
    } else {
      _ = NotificationCenter.default.addObserver(
        forName: UIScreen.capturedDidChangeNotification, object: scene.screen, queue: .main
      ) { [weak self] _ in
        MainActor.assumeIsolated { self?.update() }
      }
    }
    update()
  }

  func enter(_ stage: Stage) {
    self.stage = stage
    // The dialog has gone once the app is active again.
    if stage != .inactive { isAskingOwner = false }
    update()
  }

  /// Leaves the app as it is behind the dialog in which the user shows that
  /// the phone is theirs.
  func willAskOwner() {
    isAskingOwner = true
  }

  /// The dialog is done, or never opened.
  func didAskOwner() {
    if stage == .active { isAskingOwner = false }
  }

  private func update() {
    let isLeaving = stage == .background || stage == .inactive && !isAskingOwner
    let isRecorded = hidesScreen && isCaptured
    guard isRecorded || isLeaving && (hidesScreen || hidesInRecentApps), let scene else {
      cover?.isHidden = true
      cover = nil
      return
    }
    let cover = cover ?? UIWindow(windowScene: scene)
    self.cover = cover
    // Also above the keyboard and what the system shows in the app.
    cover.windowLevel = .alert + 1
    cover.rootViewController = CoverPage(saysWhy: isRecorded)
    cover.isHidden = false
  }

  private var isCaptured: Bool {
    guard let scene else { return false }
    if #available(iOS 17, *) { return scene.traitCollection.sceneCaptureState == .active }
    return scene.screen.isCaptured
  }
}

/// An empty page. While the screen is recorded, it says so: the user looks at
/// it as well, and cannot know what became of the page.
private final class CoverPage: UIViewController {
  private let saysWhy: Bool

  init(saysWhy: Bool) {
    self.saysWhy = saysWhy
    super.init(nibName: nil, bundle: nil)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { fatalError("no storyboard has it") }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .systemBackground
    guard saysWhy else { return }
    let text = UILabel()
    text.text = NSLocalizedString("SCREEN_IS_RECORDED", comment: "Instead of a page with a secret")
    text.font = .preferredFont(forTextStyle: .body)
    text.adjustsFontForContentSizeCategory = true
    text.numberOfLines = 0
    text.textAlignment = .center
    text.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(text)
    let margins = view.layoutMarginsGuide
    NSLayoutConstraint.activate([
      text.centerYAnchor.constraint(equalTo: margins.centerYAnchor),
      text.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
      text.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
    ])
  }
}
